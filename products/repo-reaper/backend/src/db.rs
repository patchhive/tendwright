use anyhow::{Context, Result};
use chrono::Utc;
use once_cell::sync::Lazy;
use patchhive_product_core::contract::TargetSelectionMode;
use patchhive_product_core::scheduling::{
    self, ProductSchedule, SaveSchedule, DEFAULT_SCHEDULE_APPROVAL_POLICY,
};
use patchhive_product_core::secrets::TokenProtector;
use patchhive_product_core::sqlite::{
    classify_error, product_db_path, PooledSqliteConnection, SqliteOperatorIssue, SqlitePool,
};
use rusqlite::{params, OptionalExtension, TransactionBehavior::Immediate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::state::{process_worker_limit, AgentConfig};

const ACTIVE_AGENTS_SETTING: &str = "active_agents_json";
const OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";
pub const RUN_SCHEDULE_ACTION: &str = "run";
pub const DRY_RUN_SCHEDULE_ACTION: &str = "dry_run";
const GUARDED_WRITE_SCHEDULE_APPROVAL_POLICY: &str = "guarded_write_auto";

/// How long to wait for a busy database before giving up.
const PATIENCE: Duration = Duration::from_secs(10);

static DB_POOL: Lazy<SqlitePool> = Lazy::new(|| {
    let own = std::env::var("REAPER_DB_POOL_SIZE").ok();
    let suite = std::env::var("PATCHHIVE_DB_POOL_SIZE").ok();
    let size = pool_size(own, suite, process_worker_limit());
    SqlitePool::new(db_path(), "RepoReaper").with_max_connections(size)
});

/// Room for every worker at once, next to the page and the background loops. Only RepoReaper's
/// own setting can make it smaller.
fn pool_size(own: Option<String>, suite: Option<String>, workers: usize) -> usize {
    let read = |size: Option<String>| size?.parse().ok().filter(|size| *size > 0);
    read(own).unwrap_or_else(|| read(suite).unwrap_or(0).max(workers + 4))
}

pub fn db_path() -> PathBuf {
    PathBuf::from(product_db_path("REAPER_DB_PATH", "repo-reaper.db"))
}

pub fn get_conn() -> Result<PooledSqliteConnection<'static>> {
    Ok(DB_POOL.get()?)
}

/// Try again for a while, without holding up the runtime in between, as long as the database is
/// busy: all connections are in use, or another program is writing.
async fn when_free<T>(work: impl Fn() -> Result<T>) -> Result<T> {
    let give_up = Instant::now() + PATIENCE;
    loop {
        let done = work();
        let busy = done.as_ref().is_err_and(|error| {
            let error = error.downcast_ref::<rusqlite::Error>();
            error.is_some_and(|error| classify_error(error) == SqliteOperatorIssue::Busy)
        });
        if !busy || Instant::now() >= give_up {
            return done;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A connection for a read that work depends on.
pub async fn wait_for_conn() -> Result<PooledSqliteConnection<'static>> {
    when_free(get_conn).await
}

/// Save what must not get lost, and say in the log if that fails. `work` can run more than once,
/// so it must save everything or nothing.
pub async fn save<T>(what: &str, work: impl Fn() -> Result<T>) -> Result<T> {
    let saved = when_free(work).await;
    saved.inspect_err(|error| tracing::error!("RepoReaper could not save {what}: {error:#}"))
}

pub fn init_db() -> Result<()> {
    let conn = get_conn()?;
    conn.execute_batch(SCHEMA)?;
    conn.execute_batch(crate::recovery::SCHEMA)?;
    scheduling::init_schema(&conn)?;
    // TrustGate's own tables, so that rules and reviews are still there in the suite.
    patchhive_trust_gate_engine::store::init(&conn)?;
    // Repository scope comes from the suite-wide store; RepoReaper's own
    // `repo_reaper_repo_lists` becomes migration input and is no longer read.
    // This matters most here: RepoReaper is the write-capable product, so it is the
    // one where a list that disagrees with the rest of the suite opens a PR nobody
    // wanted.
    patchhive_product_core::repo_policy::init_and_migrate(&conn, "repo-reaper")?;
    migrate_legacy_schedules(&conn)?;
    add_missing_columns(&conn)?;
    Ok(())
}

/// Existing installs predate these columns; add them in place rather than
/// resetting anyone's history.
fn add_missing_columns(conn: &rusqlite::Connection) -> Result<()> {
    for (table, column, kind) in [
        (
            "repo_reaper_pr_tracking",
            "follow_up_count",
            "INTEGER DEFAULT 0",
        ),
        ("repo_reaper_issue_attempts", "failed_issue_version", "TEXT"),
        ("repo_reaper_runs", "operation_id", "TEXT"),
        ("repo_reaper_runs", "ending_json", "TEXT"),
    ] {
        let existing: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
            [table, column],
            |row| row.get(0),
        )?;
        if existing == 0 {
            conn.execute(
                &format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"),
                [],
            )?;
        }
    }
    // One operation is one run, however often it is sent.
    conn.execute(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_repo_reaper_runs_operation
         ON repo_reaper_runs(operation_id)",
        [],
    )?;
    Ok(())
}

fn migrate_legacy_schedules(conn: &rusqlite::Connection) -> Result<()> {
    let mut statement =
        conn.prepare("SELECT id, cron_expr, config_json, enabled FROM repo_reaper_scheduled_runs")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, i64>(3)? != 0,
        ))
    })?;
    let legacy = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);

    for (name, cadence, payload_json, enabled) in legacy {
        // Move, not copy: this runs on every start, and a schedule left here comes
        // back after an operator deletes it.
        let retire = || {
            conn.execute(
                "DELETE FROM repo_reaper_scheduled_runs WHERE id = ?1",
                [&name],
            )
        };
        if scheduling::get(conn, "repo-reaper", RUN_SCHEDULE_ACTION, &name)?.is_some() {
            retire()?;
            continue;
        }
        let payload: Value = serde_json::from_str(&payload_json)
            .with_context(|| format!("legacy RepoReaper schedule `{name}` has invalid JSON"))?;
        let target_selection_mode = payload
            .get("target_repo")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(|_| TargetSelectionMode::Direct)
            .unwrap_or(TargetSelectionMode::Discovery);
        scheduling::save(
            conn,
            SaveSchedule {
                name: &name,
                product: "repo-reaper",
                action_id: RUN_SCHEDULE_ACTION,
                payload: &payload,
                target_selection_mode,
                cadence_hours: legacy_cadence_hours(&cadence),
                enabled,
                approval_policy: GUARDED_WRITE_SCHEDULE_APPROVAL_POLICY,
            },
        )?;
        retire()?;
    }
    Ok(())
}

fn legacy_cadence_hours(value: &str) -> u32 {
    match value.trim() {
        "hourly" | "0 * * * *" => 1,
        "weekly" | "0 3 * * 0" => 168,
        _ => 24,
    }
}

pub fn schedule_action(value: &str) -> Result<&'static str> {
    match value.trim() {
        RUN_SCHEDULE_ACTION => Ok(RUN_SCHEDULE_ACTION),
        DRY_RUN_SCHEDULE_ACTION | "dry-run" => Ok(DRY_RUN_SCHEDULE_ACTION),
        _ => anyhow::bail!("RepoReaper schedule action must be `run` or `dry_run`"),
    }
}

pub fn list_product_schedules(action_id: &str) -> Result<Vec<ProductSchedule>> {
    let action_id = schedule_action(action_id)?;
    let conn = get_conn()?;
    scheduling::list(&conn, "repo-reaper", action_id)
}

pub fn get_product_schedule(action_id: &str, name: &str) -> Result<Option<ProductSchedule>> {
    let action_id = schedule_action(action_id)?;
    let conn = get_conn()?;
    scheduling::get(&conn, "repo-reaper", action_id, name)
}

pub fn save_product_schedule(
    action_id: &str,
    name: &str,
    payload: &Value,
    target_selection_mode: TargetSelectionMode,
    cadence_hours: u32,
    enabled: bool,
) -> Result<ProductSchedule> {
    let action_id = schedule_action(action_id)?;
    let approval_policy = if action_id == RUN_SCHEDULE_ACTION {
        GUARDED_WRITE_SCHEDULE_APPROVAL_POLICY
    } else {
        DEFAULT_SCHEDULE_APPROVAL_POLICY
    };
    let conn = get_conn()?;
    scheduling::save(
        &conn,
        SaveSchedule {
            name,
            product: "repo-reaper",
            action_id,
            payload,
            target_selection_mode,
            cadence_hours,
            enabled,
            approval_policy,
        },
    )
}

pub fn delete_product_schedule(action_id: &str, name: &str) -> Result<bool> {
    let action_id = schedule_action(action_id)?;
    let conn = get_conn()?;
    scheduling::delete(&conn, "repo-reaper", action_id, name)
}

pub fn claim_due_product_schedules(action_id: &str, limit: usize) -> Result<Vec<ProductSchedule>> {
    let action_id = schedule_action(action_id)?;
    let mut conn = get_conn()?;
    scheduling::claim_due(&mut conn, "repo-reaper", action_id, limit)
}

pub fn record_product_schedule_result(
    action_id: &str,
    name: &str,
    result: scheduling::ScheduleExecutionResult,
) -> Result<bool> {
    let action_id = schedule_action(action_id)?;
    let conn = get_conn()?;
    scheduling::record_result(&conn, "repo-reaper", action_id, name, result)
}

pub fn health_check() -> bool {
    get_conn().is_ok_and(|conn| patchhive_product_core::sqlite::schema_readable(&conn))
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS repo_reaper_runs (
    id TEXT PRIMARY KEY, started_at TEXT, finished_at TEXT,
    total_fixed INTEGER DEFAULT 0, total_attempted INTEGER DEFAULT 0,
    total_cost_usd REAL DEFAULT 0.0, status TEXT DEFAULT 'running',
    config_json TEXT, dry_run INTEGER DEFAULT 0,
    operation_id TEXT, ending_json TEXT
);
CREATE TABLE IF NOT EXISTS repo_reaper_issue_attempts (
    id TEXT PRIMARY KEY, run_id TEXT, repo TEXT, issue_number INTEGER,
    issue_title TEXT, issue_url TEXT, status TEXT, skip_reason TEXT,
    pr_url TEXT, pr_number INTEGER,
    reaper_agent TEXT, smith_agent TEXT, gatekeeper_agent TEXT,
    started_at TEXT, finished_at TEXT, duration_seconds REAL,
    cost_usd REAL DEFAULT 0.0, patch_diff TEXT, error_msg TEXT,
    confidence INTEGER DEFAULT 0, failed_issue_version TEXT,
    FOREIGN KEY(run_id) REFERENCES repo_reaper_runs(id)
);
CREATE TABLE IF NOT EXISTS repo_reaper_rejected_patches (
    id TEXT PRIMARY KEY,
    run_id TEXT,
    repo TEXT,
    issue_number INTEGER,
    issue_title TEXT,
    reason TEXT,
    smith_feedback TEXT,
    confidence INTEGER,
    patch_diff TEXT,
    created_at TEXT
);
CREATE TABLE IF NOT EXISTS repo_reaper_agent_performance (
    agent_name TEXT, provider TEXT, model TEXT, role TEXT,
    total_fixed INTEGER DEFAULT 0, total_skipped INTEGER DEFAULT 0,
    total_errors INTEGER DEFAULT 0, total_cost_usd REAL DEFAULT 0.0,
    PRIMARY KEY(agent_name, provider, model, role)
);
CREATE TABLE IF NOT EXISTS repo_reaper_team_presets (
    name TEXT PRIMARY KEY, agents_json TEXT, created_at TEXT
);
CREATE TABLE IF NOT EXISTS repo_reaper_repo_lists (
    repo TEXT PRIMARY KEY, list_type TEXT, added_at TEXT
);
CREATE TABLE IF NOT EXISTS repo_reaper_scheduled_runs (
    id TEXT PRIMARY KEY, cron_expr TEXT, config_json TEXT,
    enabled INTEGER DEFAULT 1, last_run TEXT, next_run TEXT
);
CREATE TABLE IF NOT EXISTS repo_reaper_pr_tracking (
    pr_number INTEGER, repo TEXT, run_id TEXT, opened_at TEXT,
    last_checked TEXT, state TEXT DEFAULT 'open',
    merged INTEGER DEFAULT 0, review_state TEXT,
    follow_up_count INTEGER DEFAULT 0,
    PRIMARY KEY(pr_number, repo)
);
CREATE TABLE IF NOT EXISTS repo_reaper_pr_reservation_commits (
    reservation_id TEXT PRIMARY KEY,
    state_kind TEXT NOT NULL,
    state_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_repo_reaper_pr_reservation_commits_state
    ON repo_reaper_pr_reservation_commits(state_kind, updated_at);
CREATE TABLE IF NOT EXISTS repo_reaper_dry_stalk_runs (
    run_id TEXT PRIMARY KEY,
    repos_json TEXT NOT NULL,
    issues_json TEXT NOT NULL,
    report_json TEXT,
    scoring_available INTEGER DEFAULT 0,
    analysis_available INTEGER DEFAULT 0,
    FOREIGN KEY(run_id) REFERENCES repo_reaper_runs(id)
);
CREATE TABLE IF NOT EXISTS repo_reaper_run_artifacts (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    attempt_id TEXT,
    phase TEXT NOT NULL,
    kind TEXT NOT NULL,
    status TEXT NOT NULL,
    message TEXT NOT NULL,
    metadata_json TEXT,
    created_at TEXT NOT NULL,
    FOREIGN KEY(run_id) REFERENCES repo_reaper_runs(id)
);
CREATE INDEX IF NOT EXISTS idx_repo_reaper_run_artifacts_run_sequence
    ON repo_reaper_run_artifacts(run_id, sequence);
CREATE TABLE IF NOT EXISTS repo_reaper_settings (
    key TEXT PRIMARY KEY, value TEXT
);
";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PrReservationCommitState {
    Pending {
        pr_url: String,
        attempts: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        last_error: Option<String>,
    },
    Committed {
        pr_url: String,
        committed_at: String,
    },
    /// HiveCore will never accept it, so nobody asks again.
    Rejected { pr_url: String, reason: String },
    Unknown {
        raw_state: String,
        raw_evidence: Value,
    },
}

impl PrReservationCommitState {
    fn kind(&self) -> &str {
        match self {
            Self::Pending { .. } => "pending",
            Self::Committed { .. } => "committed",
            Self::Rejected { .. } => "rejected",
            Self::Unknown { .. } => "unknown",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingPrReservationCommit {
    pub reservation_id: String,
    pub pr_url: String,
}

/// One try every 30 seconds, so a day.
const MAX_COMMIT_TRIES: u32 = 2_880;

fn save_pr_reservation_commit_state(
    conn: &rusqlite::Connection,
    reservation_id: &str,
    state: &PrReservationCommitState,
) -> Result<()> {
    let state_json = serde_json::to_string(state)?;
    conn.execute(
        r#"
        INSERT INTO repo_reaper_pr_reservation_commits
          (reservation_id, state_kind, state_json, updated_at)
        VALUES (?1, ?2, ?3, ?4)
        ON CONFLICT(reservation_id) DO UPDATE SET
          state_kind = excluded.state_kind,
          state_json = excluded.state_json,
          updated_at = excluded.updated_at
        "#,
        params![
            reservation_id,
            state.kind(),
            state_json,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

pub fn record_pr_reservation_commit_pending(reservation_id: &str, pr_url: &str) -> Result<()> {
    record_pr_reservation_commit_pending_in(&*get_conn()?, reservation_id, pr_url)
}

pub fn record_pr_reservation_commit_pending_in(
    conn: &rusqlite::Connection,
    reservation_id: &str,
    pr_url: &str,
) -> Result<()> {
    save_pr_reservation_commit_state(
        conn,
        reservation_id,
        &PrReservationCommitState::Pending {
            pr_url: pr_url.to_string(),
            attempts: 0,
            last_error: None,
        },
    )
}

pub fn record_pr_reservation_commit_failure(
    reservation_id: &str,
    pr_url: &str,
    error: &str,
) -> Result<()> {
    let attempts = pending_pr_reservation_commit_state(reservation_id)?
        .and_then(|state| match state {
            PrReservationCommitState::Pending { attempts, .. } => attempts.checked_add(1),
            _ => None,
        })
        .unwrap_or(1);
    if attempts >= MAX_COMMIT_TRIES {
        return record_pr_reservation_rejected(reservation_id, pr_url, error);
    }
    save_pr_reservation_commit_state(
        &*get_conn()?,
        reservation_id,
        &PrReservationCommitState::Pending {
            pr_url: pr_url.to_string(),
            attempts,
            last_error: Some(error.to_string()),
        },
    )
}

/// Stop asking HiveCore to count a pull request that it does not accept.
pub fn record_pr_reservation_rejected(
    reservation_id: &str,
    pr_url: &str,
    reason: &str,
) -> Result<()> {
    tracing::error!(
        reservation_id,
        pr_url,
        "HiveCore does not count this pull request: {reason}"
    );
    let (pr_url, reason) = (pr_url.to_string(), reason.to_string());
    save_pr_reservation_commit_state(
        &*get_conn()?,
        reservation_id,
        &PrReservationCommitState::Rejected { pr_url, reason },
    )
}

pub fn record_pr_reservation_committed(reservation_id: &str, pr_url: &str) -> Result<()> {
    save_pr_reservation_commit_state(
        &*get_conn()?,
        reservation_id,
        &PrReservationCommitState::Committed {
            pr_url: pr_url.to_string(),
            committed_at: Utc::now().to_rfc3339(),
        },
    )
}

fn pending_pr_reservation_commit_state(
    reservation_id: &str,
) -> Result<Option<PrReservationCommitState>> {
    let conn = get_conn()?;
    let stored = conn
        .query_row(
            "SELECT state_kind, state_json FROM repo_reaper_pr_reservation_commits WHERE reservation_id = ?1",
            [reservation_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((raw_state, raw_json)) = stored else {
        return Ok(None);
    };
    let raw_evidence = serde_json::from_str::<Value>(&raw_json).unwrap_or(Value::Null);
    let state = serde_json::from_value::<PrReservationCommitState>(raw_evidence.clone())
        .ok()
        .filter(|state| state.kind() == raw_state)
        .unwrap_or(PrReservationCommitState::Unknown {
            raw_state,
            raw_evidence,
        });
    Ok(Some(state))
}

pub fn pending_pr_reservation_commits(limit: u32) -> Result<Vec<PendingPrReservationCommit>> {
    let conn = get_conn()?;
    let mut statement = conn.prepare(
        "SELECT reservation_id, state_kind, state_json FROM repo_reaper_pr_reservation_commits WHERE state_kind = 'pending' ORDER BY updated_at ASC LIMIT ?1",
    )?;
    let rows = statement.query_map([limit.clamp(1, 100)], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut pending = Vec::new();
    for row in rows {
        let (reservation_id, raw_state, raw_json) = row?;
        let raw_evidence = serde_json::from_str::<Value>(&raw_json).unwrap_or(Value::Null);
        let state = serde_json::from_value::<PrReservationCommitState>(raw_evidence.clone())
            .ok()
            .filter(|state| state.kind() == raw_state)
            .unwrap_or(PrReservationCommitState::Unknown {
                raw_state,
                raw_evidence,
            });
        if let PrReservationCommitState::Pending { pr_url, .. } = state {
            pending.push(PendingPrReservationCommit {
                reservation_id,
                pr_url,
            });
        }
    }
    Ok(pending)
}

pub fn get_lifetime_cost() -> Result<f64> {
    let cost = get_conn()?.query_row(
        "SELECT COALESCE(SUM(total_cost_usd), 0.0) FROM repo_reaper_runs WHERE status<>'running'",
        [],
        |r| r.get(0),
    )?;
    Ok(cost)
}

pub fn agent_token_protector() -> TokenProtector {
    TokenProtector::from_env_candidates(&["REAPER_ENCRYPTION_KEY", "PATCHHIVE_ENCRYPTION_KEY"])
}

pub fn load_active_agents() -> Result<Vec<AgentConfig>> {
    let raw = get_setting(ACTIVE_AGENTS_SETTING, "");
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    agents_from_storage_json(&raw)
}

pub fn save_active_agents(agents: &[AgentConfig]) -> Result<()> {
    let encoded = agents_to_storage_json(agents)?;
    set_setting(ACTIVE_AGENTS_SETTING, &encoded)
}

pub fn migrate_agent_secret_storage() -> Result<()> {
    let protector = agent_token_protector();
    if !protector.configured() {
        return Ok(());
    }

    let raw_active_agents = get_setting(ACTIVE_AGENTS_SETTING, "");
    if !raw_active_agents.trim().is_empty() {
        let active_agents: Vec<AgentConfig> = serde_json::from_str(&raw_active_agents)
            .context("failed to decode RepoReaper active agent team during migration")?;
        let migrated = agents_to_storage_json(&active_agents)?;
        set_setting(ACTIVE_AGENTS_SETTING, &migrated)?;
    }

    let conn = get_conn()?;
    let presets = {
        let mut stmt = conn.prepare("SELECT name, agents_json FROM repo_reaper_team_presets")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.flatten().collect::<Vec<_>>()
    };

    for (name, raw_agents) in presets {
        let agents: Vec<AgentConfig> = serde_json::from_str(&raw_agents)
            .with_context(|| format!("failed to decode RepoReaper team preset {name}"))?;
        let migrated = agents_to_storage_json(&agents)?;
        conn.execute(
            "UPDATE repo_reaper_team_presets SET agents_json=?1 WHERE name=?2",
            params![migrated, name],
        )?;
    }

    Ok(())
}

pub fn migrate_openrouter_provider_storage() -> Result<usize> {
    let mut migrated = 0;
    let raw_active_agents = get_setting(ACTIVE_AGENTS_SETTING, "");
    if !raw_active_agents.trim().is_empty() {
        let mut agents: Vec<AgentConfig> = serde_json::from_str(&raw_active_agents)
            .context("failed to decode RepoReaper active agents for OpenRouter migration")?;
        let changed = normalize_openrouter_agents(&mut agents);
        if changed > 0 {
            set_setting(ACTIVE_AGENTS_SETTING, &serde_json::to_string(&agents)?)?;
            migrated += changed;
        }
    }

    let conn = get_conn()?;
    let presets = {
        let mut statement =
            conn.prepare("SELECT name, agents_json FROM repo_reaper_team_presets")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (name, raw_agents) in presets {
        let mut agents: Vec<AgentConfig> = serde_json::from_str(&raw_agents)
            .with_context(|| format!("failed to decode RepoReaper preset {name}"))?;
        let changed = normalize_openrouter_agents(&mut agents);
        if changed == 0 {
            continue;
        }
        conn.execute(
            "UPDATE repo_reaper_team_presets SET agents_json=?1 WHERE name=?2",
            params![serde_json::to_string(&agents)?, name],
        )?;
        migrated += changed;
    }
    Ok(migrated)
}

pub fn normalize_openrouter_agent(agent: &mut AgentConfig) -> bool {
    let is_openrouter_base = agent
        .base_url
        .as_deref()
        .is_some_and(|base| base.trim().trim_end_matches('/') == OPENROUTER_BASE_URL);
    if agent.provider == "custom" && is_openrouter_base {
        agent.provider = "openrouter".to_string();
        return true;
    }
    false
}

pub fn normalize_codex_agent(agent: &mut AgentConfig) -> bool {
    if agent.provider != "codex" {
        return false;
    }
    let changed = agent.base_url.is_some() || agent.api_key.is_some();
    agent.base_url = None;
    agent.api_key = None;
    changed
}

fn normalize_openrouter_agents(agents: &mut [AgentConfig]) -> usize {
    agents
        .iter_mut()
        .map(|agent| usize::from(normalize_openrouter_agent(agent)))
        .sum()
}

pub fn agents_to_storage_json(agents: &[AgentConfig]) -> Result<String> {
    let protector = agent_token_protector();
    let protected = agents
        .iter()
        .map(|agent| protect_agent_for_storage(agent, &protector))
        .collect::<Result<Vec<_>>>()?;
    serde_json::to_string(&protected).context("failed to encode RepoReaper agent team")
}

pub fn agents_from_storage_json(raw: &str) -> Result<Vec<AgentConfig>> {
    let protector = agent_token_protector();
    let stored: Vec<AgentConfig> =
        serde_json::from_str(raw).context("failed to decode RepoReaper agent team")?;
    stored
        .into_iter()
        .map(|agent| reveal_agent_from_storage(agent, &protector))
        .collect()
}

fn protect_agent_for_storage(
    agent: &AgentConfig,
    protector: &TokenProtector,
) -> Result<AgentConfig> {
    let mut stored = agent.clone();
    normalize_codex_agent(&mut stored);
    stored.api_key = protect_optional_secret(stored.api_key.as_deref(), protector)
        .with_context(|| format!("failed to protect API key for {}", stored.name))?;
    stored.bot_token = protect_optional_secret(stored.bot_token.as_deref(), protector)
        .with_context(|| format!("failed to protect bot token for {}", stored.name))?;
    Ok(stored)
}

fn reveal_agent_from_storage(
    mut agent: AgentConfig,
    protector: &TokenProtector,
) -> Result<AgentConfig> {
    agent.api_key = reveal_optional_secret(agent.api_key.as_deref(), protector)
        .with_context(|| format!("failed to reveal API key for {}", agent.name))?;
    agent.bot_token = reveal_optional_secret(agent.bot_token.as_deref(), protector)
        .with_context(|| format!("failed to reveal bot token for {}", agent.name))?;
    normalize_codex_agent(&mut agent);
    Ok(agent)
}

fn protect_optional_secret(
    value: Option<&str>,
    protector: &TokenProtector,
) -> Result<Option<String>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if TokenProtector::is_encrypted_value(value) {
        return Ok(Some(value.to_string()));
    }
    if !protector.configured() {
        return Ok(None);
    }
    protector.protect_for_storage(value).map(Some)
}

fn reveal_optional_secret(
    value: Option<&str>,
    protector: &TokenProtector,
) -> Result<Option<String>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    protector.reveal_from_storage(value).map(Some)
}

#[derive(Clone, Copy)]
pub struct RunStart<'a> {
    pub run_id: &'a str,
    pub config_json: &'a str,
    pub dry_run: bool,
    /// The caller's own id for this run. A second run with the same id does not start.
    pub operation_id: Option<&'a str>,
}

pub struct RunArtifactInput<'a> {
    pub run_id: &'a str,
    pub attempt_id: Option<&'a str>,
    pub phase: &'a str,
    pub kind: &'a str,
    pub status: &'a str,
    pub message: &'a str,
    pub metadata: Option<&'a Value>,
}

fn insert_run_artifact(conn: &rusqlite::Connection, input: RunArtifactInput<'_>) -> Result<()> {
    let metadata_json = input
        .metadata
        .map(serde_json::to_string)
        .transpose()
        .context("failed to encode RepoReaper run artifact metadata")?;
    conn.execute(
        "INSERT INTO repo_reaper_run_artifacts(run_id,attempt_id,phase,kind,status,message,metadata_json,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            input.run_id,
            input.attempt_id,
            input.phase,
            input.kind,
            input.status,
            input.message,
            metadata_json,
            Utc::now().to_rfc3339(),
        ],
    )?;
    Ok(())
}

pub fn record_run_artifact(input: RunArtifactInput<'_>) -> Result<()> {
    let conn = get_conn()?;
    insert_run_artifact(&conn, input)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Done,
    NoCandidates,
    Partial,
    Failed,
    /// A gate deliberately refused the work. Distinct from `Failed`, which
    /// means RepoReaper tried and something broke.
    Skipped,
    /// A person stopped it before it was through.
    Cancelled,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::NoCandidates => "no_candidates",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
            Self::Cancelled => "cancelled",
        }
    }
}

pub fn start_run(input: RunStart<'_>) -> Result<()> {
    let mut conn = get_conn()?;
    let conn = conn.transaction_with_behavior(Immediate)?;
    conn.execute(
        "INSERT INTO repo_reaper_runs(id, started_at, status, config_json, dry_run, operation_id) VALUES(?1,?2,'running',?3,?4,?5)",
        params![
            input.run_id,
            Utc::now().to_rfc3339(),
            input.config_json,
            input.dry_run as i32,
            input.operation_id
        ],
    )?;
    insert_run_artifact(
        &conn,
        RunArtifactInput {
            run_id: input.run_id,
            attempt_id: None,
            phase: "discover",
            kind: "run.started",
            status: "started",
            message: "RepoReaper run started",
            metadata: None,
        },
    )?;
    Ok(conn.commit()?)
}

pub fn finish_run(
    run_id: &str,
    fixed: i64,
    attempted: i64,
    cost: f64,
    status: RunStatus,
) -> Result<()> {
    let mut conn = get_conn()?;
    let conn = conn.transaction_with_behavior(Immediate)?;
    conn.execute(
        "UPDATE repo_reaper_runs SET finished_at=?1, total_fixed=?2, total_attempted=?3, total_cost_usd=?4, status=?5 WHERE id=?6",
        params![
            Utc::now().to_rfc3339(),
            fixed,
            attempted,
            cost,
            status.as_str(),
            run_id
        ],
    )?;
    let metadata = serde_json::json!({
        "fixed": fixed,
        "attempted": attempted,
        "cost_usd": cost,
    });
    insert_run_artifact(
        &conn,
        RunArtifactInput {
            run_id,
            attempt_id: None,
            phase: "cleanup",
            kind: "run.finished",
            status: status.as_str(),
            message: "RepoReaper run finished",
            metadata: Some(&metadata),
        },
    )?;
    Ok(conn.commit()?)
}

pub fn save_dry_stalk_run(
    run_id: &str,
    repos: &[Value],
    issues: &[Value],
    report: Option<&Value>,
    scoring_available: bool,
    analysis_available: bool,
) -> Result<()> {
    let conn = get_conn()?;
    let repos_json = serde_json::to_string(repos).context("failed to encode dry stalk repos")?;
    let issues_json = serde_json::to_string(issues).context("failed to encode dry stalk issues")?;
    let report_json = report
        .map(serde_json::to_string)
        .transpose()
        .context("failed to encode dry stalk report")?;
    conn.execute(
        "INSERT OR REPLACE INTO repo_reaper_dry_stalk_runs(run_id, repos_json, issues_json, report_json, scoring_available, analysis_available) VALUES(?1,?2,?3,?4,?5,?6)",
        params![
            run_id,
            repos_json,
            issues_json,
            report_json,
            scoring_available as i32,
            analysis_available as i32,
        ],
    )?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueAttemptTarget {
    pub repo: String,
    pub issue_number: i64,
    pub issue_title: String,
    pub issue_url: String,
}

pub struct IssueAttemptStart<'a> {
    pub attempt_id: &'a str,
    pub run_id: &'a str,
    pub target: &'a IssueAttemptTarget,
    pub reaper_agent: &'a str,
    pub smith_agent: Option<&'a str>,
    pub gatekeeper_agent: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueAttemptStatus {
    Fixed,
    Skipped,
    Error,
}

impl IssueAttemptStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Skipped => "skipped",
            Self::Error => "error",
        }
    }
}

pub struct IssueAttemptFinish<'a> {
    pub attempt_id: &'a str,
    pub status: IssueAttemptStatus,
    pub pr_url: Option<&'a str>,
    pub pr_number: Option<i64>,
    pub cost_usd: f64,
    pub patch_diff: Option<&'a str>,
    pub error_msg: Option<&'a str>,
    pub skip_reason: Option<&'a str>,
    pub duration_seconds: Option<f64>,
    pub confidence: i32,
}

pub fn start_attempt(input: IssueAttemptStart<'_>) -> Result<()> {
    let mut conn = get_conn()?;
    let conn = conn.transaction_with_behavior(Immediate)?;
    conn.execute(
        "INSERT INTO repo_reaper_issue_attempts(id,run_id,repo,issue_number,issue_title,issue_url,status,reaper_agent,smith_agent,gatekeeper_agent,started_at)
         VALUES(?1,?2,?3,?4,?5,?6,'running',?7,?8,?9,?10)",
        params![
            input.attempt_id,
            input.run_id,
            &input.target.repo,
            input.target.issue_number,
            &input.target.issue_title,
            &input.target.issue_url,
            input.reaper_agent,
            input.smith_agent,
            input.gatekeeper_agent,
            Utc::now().to_rfc3339(),
        ],
    )?;
    let metadata = serde_json::json!({
        "repo": input.target.repo,
        "issue_number": input.target.issue_number,
        "reaper_agent": input.reaper_agent,
        "smith_agent": input.smith_agent,
        "gatekeeper_agent": input.gatekeeper_agent,
    });
    insert_run_artifact(
        &conn,
        RunArtifactInput {
            run_id: input.run_id,
            attempt_id: Some(input.attempt_id),
            phase: "attempt",
            kind: "attempt.started",
            status: "started",
            message: "Issue attempt started and agents selected",
            metadata: Some(&metadata),
        },
    )?;
    Ok(conn.commit()?)
}

pub fn finish_attempt(input: IssueAttemptFinish<'_>) -> Result<()> {
    let mut conn = get_conn()?;
    let conn = conn.transaction_with_behavior(Immediate)?;
    conn.execute(
        "UPDATE repo_reaper_issue_attempts SET status=?1,pr_url=?2,pr_number=?3,finished_at=?4,
         duration_seconds=?5,cost_usd=?6,patch_diff=?7,error_msg=?8,skip_reason=?9,confidence=?10
         WHERE id=?11",
        params![
            input.status.as_str(),
            input.pr_url,
            input.pr_number,
            Utc::now().to_rfc3339(),
            input.duration_seconds,
            input.cost_usd,
            input.patch_diff,
            input.error_msg,
            input.skip_reason,
            input.confidence,
            input.attempt_id,
        ],
    )?;
    let run_id: String = conn.query_row(
        "SELECT run_id FROM repo_reaper_issue_attempts WHERE id=?1",
        [input.attempt_id],
        |row| row.get(0),
    )?;
    let metadata = serde_json::json!({
        "pr_url": input.pr_url,
        "pr_number": input.pr_number,
        "cost_usd": input.cost_usd,
        "patch_persisted": input.patch_diff.is_some(),
        "error": input.error_msg,
        "skip_reason": input.skip_reason,
        "duration_seconds": input.duration_seconds,
        "confidence": input.confidence,
    });
    insert_run_artifact(
        &conn,
        RunArtifactInput {
            run_id: &run_id,
            attempt_id: Some(input.attempt_id),
            phase: "attempt",
            kind: "attempt.finished",
            status: input.status.as_str(),
            message: input.error_msg.unwrap_or("Issue attempt finished"),
            metadata: Some(&metadata),
        },
    )?;
    Ok(conn.commit()?)
}

/// Keep what the issue said when this attempt failed on it.
pub fn remember_failed_issue(attempt_id: &str, version: &str) -> Result<()> {
    get_conn()?.execute(
        "UPDATE repo_reaper_issue_attempts SET failed_issue_version=?1 WHERE id=?2",
        [version, attempt_id],
    )?;
    Ok(())
}

/// What the issue said at the last failure that was remembered, and when that was.
pub async fn last_failed_issue(repo: &str, issue_number: i64) -> Result<Option<(String, String)>> {
    Ok(wait_for_conn()
        .await?
        .query_row(
            "SELECT failed_issue_version, finished_at FROM repo_reaper_issue_attempts
             WHERE repo=?1 COLLATE NOCASE AND issue_number=?2 AND failed_issue_version IS NOT NULL
             ORDER BY finished_at DESC LIMIT 1",
            params![repo, issue_number],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}

pub struct RejectedPatchRecord<'a> {
    pub id: &'a str,
    pub run_id: &'a str,
    pub repo: &'a str,
    pub issue_number: i64,
    pub issue_title: &'a str,
    pub reason: &'a str,
    pub feedback: &'a str,
    pub confidence: i32,
    pub diff: &'a str,
}

pub fn save_rejected_patch(record: RejectedPatchRecord<'_>) -> Result<()> {
    let conn = get_conn()?;
    conn.execute(
        "INSERT INTO repo_reaper_rejected_patches(id,run_id,repo,issue_number,issue_title,reason,smith_feedback,confidence,patch_diff,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            record.id,
            record.run_id,
            record.repo,
            record.issue_number,
            record.issue_title,
            record.reason,
            record.feedback,
            record.confidence,
            record.diff,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

pub fn track_pr(pr_number: i64, repo: &str, run_id: &str) -> Result<()> {
    let conn = get_conn()?;
    conn.execute(
        "INSERT OR REPLACE INTO repo_reaper_pr_tracking(pr_number,repo,run_id,opened_at,state) VALUES(?1,?2,?3,?4,'open')",
        params![pr_number, repo, run_id, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

/// How many pull requests to this owner are open, as far as we know.
pub async fn open_pull_requests(owner: &str) -> Result<usize> {
    let sql = "SELECT COUNT(*) FROM repo_reaper_pr_tracking
        WHERE state != 'closed' AND merged = 0 AND lower(repo) LIKE ?1 || '/%' ESCAPE '\\'";
    let owner = owner.replace('_', "\\_");
    Ok(wait_for_conn()
        .await?
        .query_row(sql, [owner], |row| row.get(0))?)
}

/// How many maintainer-feedback follow-ups RepoReaper will attempt on one
/// pull request before it stops and leaves the thread to a human.
pub const MAX_PR_FOLLOW_UPS: i64 = 3;

#[derive(Debug, Clone)]
pub struct TrackedPullRequest {
    pub run_id: String,
    pub state: String,
    pub merged: bool,
    pub follow_up_count: i64,
}

impl TrackedPullRequest {
    /// A follow-up is only appropriate on a pull request RepoReaper still owns
    /// and has not already argued with several times.
    pub fn accepts_follow_up(&self) -> bool {
        self.state == "open" && !self.merged && self.follow_up_count < MAX_PR_FOLLOW_UPS
    }
}

/// Look up a pull request RepoReaper opened.
///
/// Returning `None` means RepoReaper did not open it, which is the difference
/// between answering its own review threads and turning up uninvited in
/// someone else's pull request.
pub async fn tracked_pull_request(
    repo: &str,
    pr_number: i64,
) -> Result<Option<TrackedPullRequest>> {
    let conn = wait_for_conn().await?;
    let mut statement = conn.prepare(
        "SELECT run_id, state, merged, COALESCE(follow_up_count, 0)
         FROM repo_reaper_pr_tracking WHERE repo=?1 AND pr_number=?2",
    )?;
    let mut rows = statement.query(params![repo, pr_number])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    Ok(Some(TrackedPullRequest {
        run_id: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
        state: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
        merged: row.get::<_, i64>(2)? != 0,
        follow_up_count: row.get(3)?,
    }))
}

pub fn record_maintainer_exclusion(repo: &str, opt_out: bool) -> Result<()> {
    let conn = get_conn()?;
    patchhive_product_core::repo_policy::upsert(
        &conn,
        &patchhive_product_core::repo_policy::RepoPolicyEntry {
            repository: repo.to_string(),
            kind: if opt_out {
                patchhive_product_core::repo_policy::PolicyKind::OptOut
            } else {
                patchhive_product_core::repo_policy::PolicyKind::Denylist
            },
            source: "repo-reaper:maintainer-engagement".into(),
            notes: "Automation halted from a trusted maintainer message.".into(),
            verified: false,
            updated_at: chrono::Utc::now().to_rfc3339(),
        },
    )
}

pub async fn repository_is_excluded(repo: &str) -> Result<bool> {
    let conn = wait_for_conn().await?;
    Ok(
        patchhive_product_core::repo_policy::entries_for(&conn, repo)?
            .into_iter()
            .any(|entry| {
                matches!(
                    entry.kind,
                    patchhive_product_core::repo_policy::PolicyKind::OptOut
                        | patchhive_product_core::repo_policy::PolicyKind::Denylist
                )
            }),
    )
}

/// Why RepoReaper may not write to this repository now, if so.
///
/// An unreadable answer is a refusal.
pub async fn github_write_refusal(http: &reqwest::Client, repo: &str) -> Option<String> {
    if let Some(reason) = opt_out_list_refusal().await {
        return Some(reason);
    }
    match repository_is_excluded(repo).await {
        Ok(false) => unlisted_write_refusal(http, repo).await,
        Ok(true) => Some(format!(
            "{repo} opted out or is on this install's denylist. Nothing is written there."
        )),
        Err(error) => Some(format!("Could not read the repository policy: {error:#}")),
    }
}

/// Why RepoReaper may not write to this repository without the public opt-out list, if so.
///
/// An install that switched the list off cannot know who opted out. An operator's allowlist
/// says nothing about the owner's wish, so only GitHub's word on who administers it counts.
pub async fn unlisted_write_refusal(http: &reqwest::Client, repo: &str) -> Option<String> {
    if !patchhive_product_core::opt_out_list::switched_off() {
        return None;
    }
    match crate::github::administers(http, repo).await {
        Ok(true) => None,
        Ok(false) => Some(format!(
            "The public opt-out list is switched off, and RepoReaper's GitHub account does not administer {repo}. Nothing is written there."
        )),
        Err(error) => Some(format!(
            "The public opt-out list is switched off, and GitHub did not say who administers {repo}: {error:#}"
        )),
    }
}

/// Why RepoReaper may not write to any repository now, if so.
pub async fn opt_out_list_refusal() -> Option<String> {
    wait_for_conn()
        .await
        .and_then(|conn| patchhive_product_core::opt_out_list::write_refusal(&conn))
        .unwrap_or_else(|error| Some(format!("Could not read the public opt-out list: {error:#}")))
}

/// Count a follow-up attempt against the pull request's cap.
///
/// Recorded when the attempt starts, so a crashed or failed follow-up still
/// consumes its budget and cannot be retried indefinitely.
pub fn record_pr_follow_up(repo: &str, pr_number: i64) -> Result<i64> {
    let mut conn = get_conn()?;
    let conn = conn.transaction_with_behavior(Immediate)?;
    conn.execute(
        "UPDATE repo_reaper_pr_tracking
         SET follow_up_count = COALESCE(follow_up_count, 0) + 1
         WHERE repo=?1 AND pr_number=?2",
        params![repo, pr_number],
    )?;
    let count = conn.query_row(
        "SELECT COALESCE(follow_up_count, 0) FROM repo_reaper_pr_tracking WHERE repo=?1 AND pr_number=?2",
        params![repo, pr_number],
        |row| row.get(0),
    )?;
    conn.commit()?;
    Ok(count)
}

pub fn update_perf(
    agent_name: &str,
    provider: &str,
    model: &str,
    role: &str,
    outcome: &str,
    cost: f64,
) -> Result<()> {
    let mut conn = get_conn()?;
    let conn = conn.transaction_with_behavior(Immediate)?;
    conn.execute(
        "INSERT INTO repo_reaper_agent_performance(agent_name,provider,model,role,total_fixed,total_skipped,total_errors,total_cost_usd)
         VALUES(?1,?2,?3,?4,0,0,0,0) ON CONFLICT(agent_name,provider,model,role) DO NOTHING",
        params![agent_name, provider, model, role],
    )?;
    match outcome {
        "fixed" => {
            conn.execute(
                "UPDATE repo_reaper_agent_performance
                 SET total_fixed=total_fixed+1, total_cost_usd=total_cost_usd+?1
                 WHERE agent_name=?2 AND provider=?3 AND model=?4 AND role=?5",
                params![cost, agent_name, provider, model, role],
            )?;
        }
        "skipped" => {
            conn.execute(
                "UPDATE repo_reaper_agent_performance
                 SET total_skipped=total_skipped+1, total_cost_usd=total_cost_usd+?1
                 WHERE agent_name=?2 AND provider=?3 AND model=?4 AND role=?5",
                params![cost, agent_name, provider, model, role],
            )?;
        }
        _ => {
            conn.execute(
                "UPDATE repo_reaper_agent_performance
                 SET total_errors=total_errors+1, total_cost_usd=total_cost_usd+?1
                 WHERE agent_name=?2 AND provider=?3 AND model=?4 AND role=?5",
                params![cost, agent_name, provider, model, role],
            )?;
        }
    }
    Ok(conn.commit()?)
}

pub fn get_setting(key: &str, default: &str) -> String {
    let Ok(conn) = get_conn() else {
        return default.to_string();
    };
    conn.query_row(
        "SELECT value FROM repo_reaper_settings WHERE key=?1",
        params![key],
        |r| r.get::<_, String>(0),
    )
    .unwrap_or_else(|_| default.to_string())
}

pub fn set_setting(key: &str, value: &str) -> Result<()> {
    let conn = get_conn()?;
    conn.execute(
        "INSERT OR REPLACE INTO repo_reaper_settings(key,value) VALUES(?1,?2)",
        params![key, value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        insert_run_artifact, normalize_codex_agent, normalize_openrouter_agent, RunArtifactInput,
        TrackedPullRequest, MAX_PR_FOLLOW_UPS, SCHEMA,
    };
    use crate::state::{AgentConfig, AgentStats};
    use rusqlite::Connection;
    use serde_json::json;

    fn tracked(state: &str, merged: bool, follow_up_count: i64) -> TrackedPullRequest {
        TrackedPullRequest {
            run_id: "run_test".into(),
            state: state.into(),
            merged,
            follow_up_count,
        }
    }

    #[test]
    fn the_pool_has_room_for_every_worker_unless_its_own_setting_says_otherwise() {
        let size = |own: &str, suite: &str, workers| {
            super::pool_size(Some(own.into()), Some(suite.into()), workers)
        };
        assert_eq!(super::pool_size(None, None, 3), 7);
        assert_eq!(
            size("", "4", 9),
            13,
            "the suite's setting is meant for all products"
        );
        assert_eq!(size("0", "40", 9), 40);
        assert_eq!(size("2", "40", 9), 2);
    }

    #[test]
    fn follow_ups_stop_at_the_cap_and_on_a_finished_pull_request() {
        assert!(tracked("open", false, 0).accepts_follow_up());
        assert!(tracked("open", false, MAX_PR_FOLLOW_UPS - 1).accepts_follow_up());

        assert!(
            !tracked("open", false, MAX_PR_FOLLOW_UPS).accepts_follow_up(),
            "the cap must stop RepoReaper arguing with a maintainer indefinitely"
        );
        assert!(
            !tracked("closed", false, 0).accepts_follow_up(),
            "a closed pull request cannot take a follow-up commit"
        );
        assert!(
            !tracked("open", true, 0).accepts_follow_up(),
            "a merged pull request cannot take a follow-up commit"
        );
    }

    #[test]
    fn a_deleted_legacy_run_schedule_stays_deleted_on_the_next_start() {
        let conn = Connection::open_in_memory().expect("in-memory database");
        conn.execute_batch(super::SCHEMA).expect("schema");
        super::scheduling::init_schema(&conn).expect("schedules");
        conn.execute(
            "INSERT INTO repo_reaper_scheduled_runs (id, cron_expr, config_json, enabled)
             VALUES ('nightly-fix', 'daily', '{}', 1)",
            [],
        )
        .expect("legacy schedule");
        super::migrate_legacy_schedules(&conn).expect("first start");
        assert!(super::scheduling::delete(&conn, "repo-reaper", "run", "nightly-fix").unwrap());
        super::migrate_legacy_schedules(&conn).expect("next start");
        assert!(super::scheduling::list(&conn, "repo-reaper", "run")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn columns_are_added_in_an_upgrade_from_an_older_schema() {
        let conn = Connection::open_in_memory().expect("in-memory database");
        // The older table shapes, as an existing install would have them.
        conn.execute_batch(
            "CREATE TABLE repo_reaper_pr_tracking (
                pr_number INTEGER, repo TEXT, run_id TEXT, opened_at TEXT,
                last_checked TEXT, state TEXT DEFAULT 'open',
                merged INTEGER DEFAULT 0, review_state TEXT,
                PRIMARY KEY(pr_number, repo)
            );
            CREATE TABLE repo_reaper_issue_attempts (id TEXT PRIMARY KEY, repo TEXT);
            CREATE TABLE repo_reaper_runs (id TEXT PRIMARY KEY, status TEXT);
            INSERT INTO repo_reaper_issue_attempts(id) VALUES('attempt_a');",
        )
        .expect("legacy schema");
        conn.execute(
            "INSERT INTO repo_reaper_pr_tracking(pr_number,repo,run_id,state) VALUES(7,'patchhive/demo','run_a','open')",
            [],
        )
        .expect("seed tracked pull request");

        super::add_missing_columns(&conn).expect("migration");
        super::add_missing_columns(&conn).expect("migration is idempotent");

        let count: i64 = conn
            .query_row(
                "SELECT COALESCE(follow_up_count, 0) FROM repo_reaper_pr_tracking WHERE pr_number=7",
                [],
                |row| row.get(0),
            )
            .expect("column exists after migration");
        assert_eq!(count, 0, "existing pull requests start with no follow-ups");
        let version: Option<String> = conn
            .query_row(
                "SELECT failed_issue_version FROM repo_reaper_issue_attempts",
                [],
                |row| row.get(0),
            )
            .expect("column exists after migration");
        assert_eq!(version, None, "existing attempts hold nothing back");
    }

    #[test]
    fn run_artifacts_are_ordered_and_keep_structured_metadata() {
        let conn = Connection::open_in_memory().expect("in-memory database");
        conn.execute_batch(SCHEMA).expect("RepoReaper schema");
        conn.execute(
            "INSERT INTO repo_reaper_runs(id,started_at,status) VALUES('run_test','now','running')",
            [],
        )
        .expect("seed run");
        let metadata = json!({"runner": "docker:cargo", "passed": true});

        insert_run_artifact(
            &conn,
            RunArtifactInput {
                run_id: "run_test",
                attempt_id: Some("attempt_test"),
                phase: "validate",
                kind: "test.completed",
                status: "passed",
                message: "Validation passed",
                metadata: Some(&metadata),
            },
        )
        .expect("insert artifact");

        let (sequence, raw): (i64, String) = conn
            .query_row(
                "SELECT sequence,metadata_json FROM repo_reaper_run_artifacts WHERE run_id='run_test'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("read artifact");
        assert_eq!(sequence, 1);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&raw).unwrap(),
            metadata
        );
    }

    #[test]
    fn schema_uses_only_repo_reaper_namespaced_tables() {
        let conn = Connection::open_in_memory().expect("in-memory database");
        conn.execute_batch(SCHEMA).expect("RepoReaper schema");

        let tables = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| row.get::<_, String>(0))
                    .map(|rows| rows.flatten().collect::<Vec<_>>())
            })
            .expect("schema tables");

        assert!(tables.iter().all(|table| table.starts_with("repo_reaper_")));
        assert!(tables.iter().any(|table| table == "repo_reaper_runs"));
        assert!(!tables.iter().any(|table| table == "runs"));

        let issue_attempts_sql: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='repo_reaper_issue_attempts'",
                [],
                |row| row.get(0),
            )
            .expect("issue attempts schema");
        assert!(issue_attempts_sql.contains("REFERENCES repo_reaper_runs"));
    }

    #[test]
    fn legacy_custom_openrouter_agent_becomes_first_class_provider() {
        let mut agent = AgentConfig {
            id: "scout".into(),
            name: "Scout".into(),
            role: "scout".into(),
            provider: "custom".into(),
            model: "cohere/north-mini-code:free".into(),
            base_url: Some("https://openrouter.ai/api/v1/".into()),
            api_key: None,
            bot_token: None,
            bot_user: None,
            status: "idle".into(),
            current_task: String::new(),
            stats: AgentStats::default(),
        };

        assert!(normalize_openrouter_agent(&mut agent));
        assert_eq!(agent.provider, "openrouter");
        assert!(!normalize_openrouter_agent(&mut agent));
    }

    #[test]
    fn codex_agent_never_keeps_provider_credentials_or_base_url() {
        let mut agent = AgentConfig {
            id: "scout".into(),
            name: "Scout".into(),
            role: "scout".into(),
            provider: "codex".into(),
            model: "gpt-5.4".into(),
            base_url: Some("https://example.invalid/v1".into()),
            api_key: Some("must-not-be-stored".into()),
            bot_token: Some("github-token-remains-separate".into()),
            bot_user: None,
            status: "idle".into(),
            current_task: String::new(),
            stats: AgentStats::default(),
        };

        assert!(normalize_codex_agent(&mut agent));
        assert!(agent.base_url.is_none());
        assert!(agent.api_key.is_none());
        assert_eq!(
            agent.bot_token.as_deref(),
            Some("github-token-remains-separate")
        );
        assert!(!normalize_codex_agent(&mut agent));
    }
}
