use std::collections::HashSet;

use once_cell::sync::Lazy;
use patchhive_product_core::repo_policy;
use patchhive_product_core::scheduling::{
    self, ProductSchedule, SaveSchedule, DEFAULT_SCHEDULE_APPROVAL_POLICY,
};
use patchhive_product_core::scope_policy::RepoScopePolicy;
use patchhive_product_core::sqlite::{product_db_path, PooledSqliteConnection, SqlitePool};
use rusqlite::{params, types::Type};
use serde_json::Value;

use crate::models::{
    HistoryItem, OverviewCounts, RefactorScanResult, RepoListItem, ScanMetrics, ScanPreset,
    ScanRequest,
};

static DB_POOL: Lazy<SqlitePool> = Lazy::new(|| {
    SqlitePool::new(db_path(), "RefactorScout").with_pool_size_env("REFACTOR_SCOUT_DB_POOL_SIZE")
});

pub fn db_path() -> String {
    product_db_path("REFACTOR_SCOUT_DB_PATH", "refactor-scout.db")
}

fn connect() -> rusqlite::Result<PooledSqliteConnection<'static>> {
    DB_POOL.get()
}

/// A connection for repository-policy reads.
///
/// Deliberately a separate accessor rather than exposing `connect`: this is for the
/// synchronous policy filter that runs between GitHub calls. Callers open it for the
/// filter and drop it, so no handle is parked across an await. Matches SignalHive's
/// accessor of the same name — the discovery path is meant to look identical in every
/// product that has one.
pub fn policy_connection() -> anyhow::Result<rusqlite::Connection> {
    patchhive_product_core::sqlite::open_private(db_path()).map_err(Into::into)
}

pub fn health_check() -> bool {
    connect().is_ok_and(|conn| patchhive_product_core::sqlite::schema_readable(&conn))
}

pub fn init_db() -> anyhow::Result<()> {
    let conn = connect()?;
    init_schema(&conn)?;
    // Repository scope comes from the suite-wide store; RefactorScout's own
    // `refactor_scout_repo_lists` becomes migration input and is no longer read.
    repo_policy::init_and_migrate(&conn, "refactor-scout")?;
    Ok(())
}

fn init_schema(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS refactor_scout_scans (
          id TEXT PRIMARY KEY,
          created_at TEXT NOT NULL,
          repo_path TEXT NOT NULL,
          repo_name TEXT NOT NULL,
          summary TEXT NOT NULL,
          metrics_json TEXT NOT NULL,
          opportunities_json TEXT NOT NULL,
          warnings_json TEXT NOT NULL,
          trigger_type TEXT NOT NULL DEFAULT 'operator',
          schedule_name TEXT,
          target_selection_mode TEXT NOT NULL DEFAULT 'direct'
        );

        CREATE INDEX IF NOT EXISTS idx_refactor_scout_scans_created_at
        ON refactor_scout_scans(created_at DESC);

        CREATE TABLE IF NOT EXISTS refactor_scout_scan_presets (
          name TEXT PRIMARY KEY,
          params_json TEXT NOT NULL,
          target_selection_mode TEXT NOT NULL DEFAULT 'direct',
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS refactor_scout_repo_lists (
          repo TEXT PRIMARY KEY,
          list_type TEXT NOT NULL,
          added_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS refactor_scout_schema_migrations (
          name TEXT PRIMARY KEY,
          applied_at TEXT NOT NULL
        );
        "#,
    )?;
    ensure_scan_column(
        conn,
        "trigger_type",
        "ALTER TABLE refactor_scout_scans ADD COLUMN trigger_type TEXT NOT NULL DEFAULT 'operator';",
    )?;
    ensure_scan_column(
        conn,
        "schedule_name",
        "ALTER TABLE refactor_scout_scans ADD COLUMN schedule_name TEXT;",
    )?;
    ensure_scan_column(
        conn,
        "target_selection_mode",
        "ALTER TABLE refactor_scout_scans ADD COLUMN target_selection_mode TEXT NOT NULL DEFAULT 'direct';",
    )?;
    migrate_legacy_refactor_tables(conn)?;
    scheduling::init_schema(conn)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    Ok(())
}

fn migrate_legacy_refactor_tables(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    const MIGRATION_NAME: &str = "legacy-generic-tables-v1";
    let already_applied: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM refactor_scout_schema_migrations WHERE name = ?1)",
        [MIGRATION_NAME],
        |row| row.get(0),
    )?;
    if already_applied {
        return Ok(());
    }

    let legacy_scan_columns = table_columns(conn, "scans")?;
    let is_legacy_refactor_schema = legacy_scan_columns
        .iter()
        .any(|column| column == "repo_path")
        && legacy_scan_columns
            .iter()
            .any(|column| column == "metrics_json");
    if is_legacy_refactor_schema {
        migrate_legacy_table(conn, "scans", "refactor_scout_scans")?;
        migrate_legacy_table(conn, "scan_presets", "refactor_scout_scan_presets")?;
        migrate_legacy_table(conn, "repo_lists", "refactor_scout_repo_lists")?;
    }

    conn.execute(
        "INSERT INTO refactor_scout_schema_migrations(name, applied_at) VALUES (?1, ?2)",
        params![MIGRATION_NAME, chrono::Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

fn migrate_legacy_table(
    conn: &rusqlite::Connection,
    source_table: &str,
    destination_table: &str,
) -> rusqlite::Result<()> {
    let source_columns = table_columns(conn, source_table)?;
    if source_columns.is_empty() {
        return Ok(());
    }
    let source_columns = source_columns.into_iter().collect::<HashSet<_>>();
    let columns = table_columns(conn, destination_table)?
        .into_iter()
        .filter(|column| source_columns.contains(column))
        .collect::<Vec<_>>();
    if columns.is_empty() {
        return Ok(());
    }
    let columns = columns
        .iter()
        .map(|column| quote_identifier(column))
        .collect::<Vec<_>>()
        .join(", ");
    conn.execute_batch(&format!(
        "INSERT OR REPLACE INTO {} ({columns}) SELECT {columns} FROM {}",
        quote_identifier(destination_table),
        quote_identifier(source_table),
    ))
}

fn table_columns(conn: &rusqlite::Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({})", quote_identifier(table)))?;
    let columns = stmt.query_map([], |row| row.get(1))?;
    columns.collect()
}

fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

fn ensure_scan_column(
    conn: &rusqlite::Connection,
    column_name: &str,
    migration: &str,
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(refactor_scout_scans)")?;
    let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
    for column in columns {
        if column? == column_name {
            return Ok(());
        }
    }
    conn.execute_batch(migration)
}

pub fn save_scan(scan: &RefactorScanResult) -> rusqlite::Result<()> {
    let conn = connect()?;
    let metrics_json = serde_json::to_string(&scan.metrics)
        .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
    let opportunities_json = serde_json::to_string(&scan.opportunities)
        .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
    let warnings_json = serde_json::to_string(&normalize_warnings(scan.warnings.clone()))
        .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
    let summary = normalize_summary(scan.summary.clone());

    conn.execute(
        r#"
        INSERT OR REPLACE INTO refactor_scout_scans (
          id, created_at, repo_path, repo_name, summary,
          metrics_json, opportunities_json, warnings_json, trigger_type, schedule_name,
          target_selection_mode
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
        "#,
        params![
            scan.id,
            scan.created_at,
            scan.repo_path,
            scan.repo_name,
            summary,
            metrics_json,
            opportunities_json,
            warnings_json,
            scan.trigger_type,
            scan.schedule_name,
            target_selection_mode_label(scan.target_selection_mode),
        ],
    )?;
    Ok(())
}

pub fn get_scan(id: &str) -> Option<RefactorScanResult> {
    let conn = connect().ok()?;
    conn.query_row(
        r#"
        SELECT id, created_at, repo_path, repo_name, summary,
               metrics_json, opportunities_json, warnings_json, trigger_type, schedule_name,
               target_selection_mode
        FROM refactor_scout_scans
        WHERE id = ?1
        "#,
        [id],
        |row| {
            Ok(normalize_scan(RefactorScanResult {
                id: row.get(0)?,
                created_at: row.get(1)?,
                repo_path: row.get(2)?,
                repo_name: row.get(3)?,
                summary: row.get(4)?,
                metrics: parse_json_column(row.get::<_, String>(5)?, 5)?,
                opportunities: parse_json_column(row.get::<_, String>(6)?, 6)?,
                warnings: parse_json_column(row.get::<_, String>(7)?, 7)?,
                trigger_type: row.get(8)?,
                schedule_name: row.get(9)?,
                target_selection_mode: parse_target_selection_mode(&row.get::<_, String>(10)?),
            }))
        },
    )
    .ok()
}

pub fn history(limit: usize) -> Vec<HistoryItem> {
    let Ok(conn) = connect() else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(
        r#"
        SELECT id, created_at, repo_path, repo_name, summary, metrics_json,
               trigger_type, schedule_name, target_selection_mode
        FROM refactor_scout_scans
        ORDER BY created_at DESC
        LIMIT ?1
        "#,
    ) else {
        return Vec::new();
    };

    let Ok(rows) = stmt.query_map([limit as i64], |row| {
        let metrics: ScanMetrics = parse_json_column(row.get::<_, String>(5)?, 5)?;
        Ok(HistoryItem {
            id: row.get(0)?,
            created_at: row.get(1)?,
            repo_path: row.get(2)?,
            repo_name: row.get(3)?,
            summary: normalize_summary(row.get(4)?),
            opportunities: metrics.opportunities,
            high_safety: metrics.high_safety,
            medium_safety: metrics.medium_safety,
            trigger_type: row.get(6)?,
            schedule_name: row.get(7)?,
            target_selection_mode: parse_target_selection_mode(&row.get::<_, String>(8)?),
        })
    }) else {
        return Vec::new();
    };

    rows.filter_map(Result::ok).collect()
}

pub fn list_schedules() -> anyhow::Result<Vec<ProductSchedule>> {
    let conn = connect()?;
    scheduling::list(&conn, "refactor-scout", "scan")
}

pub fn list_scan_presets() -> anyhow::Result<Vec<ScanPreset>> {
    let conn = connect()?;
    let mut stmt = conn.prepare(
        r#"
        SELECT name, params_json, target_selection_mode, created_at, updated_at
        FROM refactor_scout_scan_presets
        ORDER BY updated_at DESC, name ASC
        "#,
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(ScanPreset {
            name: row.get(0)?,
            params: parse_json_column(row.get::<_, String>(1)?, 1)?,
            target_selection_mode: parse_target_selection_mode(&row.get::<_, String>(2)?),
            created_at: row.get(3)?,
            updated_at: row.get(4)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

pub fn save_scan_preset(
    name: &str,
    params_in: &ScanRequest,
    target_selection_mode: patchhive_product_core::contract::TargetSelectionMode,
) -> anyhow::Result<ScanPreset> {
    let conn = connect()?;
    let now = chrono::Utc::now().to_rfc3339();
    let created_at = conn
        .query_row(
            "SELECT created_at FROM refactor_scout_scan_presets WHERE name = ?1",
            [name],
            |row| row.get::<_, String>(0),
        )
        .unwrap_or_else(|_| now.clone());
    conn.execute(
        r#"
        INSERT OR REPLACE INTO refactor_scout_scan_presets (
          name, params_json, target_selection_mode, created_at, updated_at
        )
        VALUES (?1, ?2, ?3, ?4, ?5)
        "#,
        params![
            name,
            serde_json::to_string(params_in)?,
            target_selection_mode_label(target_selection_mode),
            created_at,
            now,
        ],
    )?;
    Ok(ScanPreset {
        name: name.to_string(),
        params: params_in.clone(),
        target_selection_mode,
        created_at,
        updated_at: now,
    })
}

pub fn delete_scan_preset(name: &str) -> anyhow::Result<bool> {
    let conn = connect()?;
    Ok(conn.execute(
        "DELETE FROM refactor_scout_scan_presets WHERE name = ?1",
        [name],
    )? > 0)
}

// One suite-wide list, not one per product. An operator who tells RefactorScout to
// stay off a repository means the whole suite: same owner, same wishes, and no reason
// the answer should depend on which product happened to ask.
pub fn list_repo_lists() -> anyhow::Result<Vec<RepoListItem>> {
    let conn = connect()?;
    let mut rows = repo_policy::list(&conn)?
        .into_iter()
        // Trust gates elevated operations RefactorScout does not perform; listing it
        // as a scan control would imply this product acts on it.
        .filter(|entry| entry.kind != repo_policy::PolicyKind::Trusted)
        .map(|entry| RepoListItem {
            repo: entry.repository,
            list_type: entry.kind.as_str().to_string(),
            added_at: entry.updated_at,
        })
        .collect::<Vec<_>>();
    rows.sort_by(|left, right| {
        left.list_type
            .cmp(&right.list_type)
            .then_with(|| left.repo.cmp(&right.repo))
    });
    Ok(rows)
}

pub fn save_repo_list(repo: &str, list_type: &str) -> anyhow::Result<RepoListItem> {
    let conn = connect()?;
    let entry = repo_policy::record_listing(&conn, repo, list_type, "refactor-scout")?;
    Ok(RepoListItem {
        repo: entry.repository,
        list_type: entry.kind.as_str().to_string(),
        added_at: entry.updated_at,
    })
}

pub fn delete_repo_list(repo: &str) -> anyhow::Result<bool> {
    let conn = connect()?;
    Ok(repo_policy::remove_listings(&conn, repo)? > 0)
}

pub fn repo_scope_policy() -> anyhow::Result<RepoScopePolicy> {
    let conn = connect()?;
    repo_policy::scope_policy(&conn)
}

pub fn get_schedule(name: &str) -> anyhow::Result<Option<ProductSchedule>> {
    let conn = connect()?;
    scheduling::get(&conn, "refactor-scout", "scan", name)
}

pub fn save_schedule(
    name: &str,
    payload: &Value,
    target_selection_mode: patchhive_product_core::contract::TargetSelectionMode,
    cadence_hours: u32,
    enabled: bool,
) -> anyhow::Result<ProductSchedule> {
    let conn = connect()?;
    scheduling::save(
        &conn,
        SaveSchedule {
            name,
            product: "refactor-scout",
            action_id: "scan",
            payload,
            target_selection_mode,
            cadence_hours,
            enabled,
            approval_policy: DEFAULT_SCHEDULE_APPROVAL_POLICY,
        },
    )
}

pub fn recently_scanned_repositories(
    schedule_name: &str,
    cooldown_days: u32,
) -> anyhow::Result<HashSet<String>> {
    let conn = connect()?;
    let cutoff = (chrono::Utc::now() - chrono::Duration::days(cooldown_days.clamp(1, 365) as i64))
        .to_rfc3339();
    let mut stmt = conn.prepare(
        r#"
        SELECT DISTINCT repo_path
        FROM refactor_scout_scans
        WHERE trigger_type = 'schedule'
          AND schedule_name = ?1
          AND target_selection_mode = 'discovery'
          AND created_at >= ?2
        "#,
    )?;
    let rows = stmt.query_map(params![schedule_name, cutoff], |row| {
        row.get::<_, String>(0)
    })?;
    rows.collect::<rusqlite::Result<HashSet<_>>>()
        .map_err(Into::into)
}

pub fn delete_schedule(name: &str) -> anyhow::Result<bool> {
    let conn = connect()?;
    scheduling::delete(&conn, "refactor-scout", "scan", name)
}

pub fn claim_due_schedules(limit: usize) -> anyhow::Result<Vec<ProductSchedule>> {
    let mut conn = connect()?;
    scheduling::claim_due(&mut conn, "refactor-scout", "scan", limit)
}

pub fn record_schedule_result(
    name: &str,
    result: scheduling::ScheduleExecutionResult,
) -> anyhow::Result<bool> {
    let conn = connect()?;
    scheduling::record_result(&conn, "refactor-scout", "scan", name, result)
}

pub fn overview_counts() -> OverviewCounts {
    let Ok(conn) = connect() else {
        return OverviewCounts::default();
    };
    let Ok(mut stmt) = conn.prepare(
        r#"
        SELECT repo_path, repo_name, metrics_json
        FROM refactor_scout_scans
        ORDER BY created_at DESC
        "#,
    ) else {
        return OverviewCounts::default();
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            parse_json_column::<ScanMetrics>(row.get::<_, String>(2)?, 2)?,
        ))
    }) else {
        return OverviewCounts::default();
    };

    let mut counts = OverviewCounts::default();
    let mut repos = HashSet::new();

    for row in rows.flatten() {
        let (repo_path, repo_name, metrics) = row;
        counts.scans += 1;
        repos.insert(repo_path);
        counts.opportunities += metrics.opportunities;
        counts.high_safety += metrics.high_safety;
        counts.medium_safety += metrics.medium_safety;
        counts.large_file_count += metrics.large_file_count;
        counts.long_function_count += metrics.long_function_count;
        counts.repeated_literal_count += metrics.repeated_literal_count;
        if counts.last_repo.is_empty() {
            counts.last_repo = repo_name;
        }
    }

    counts.repos = repos.len() as u32;
    counts
}

fn parse_json_column<T: serde::de::DeserializeOwned>(
    json: String,
    column: usize,
) -> rusqlite::Result<T> {
    serde_json::from_str(&json)
        .map_err(|err| rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(err)))
}

fn normalize_scan(mut scan: RefactorScanResult) -> RefactorScanResult {
    scan.summary = normalize_summary(scan.summary);
    scan.warnings = normalize_warnings(scan.warnings);
    scan
}

fn normalize_summary(summary: String) -> String {
    let trimmed = summary.trim_end();
    if trimmed.ends_with("..") {
        format!("{}.", trimmed.trim_end_matches('.'))
    } else {
        summary
    }
}

fn normalize_warnings(warnings: Vec<String>) -> Vec<String> {
    warnings
        .into_iter()
        .filter(|warning| !generated_cache_warning(warning))
        .collect()
}

fn generated_cache_warning(warning: &str) -> bool {
    warning.contains("/.vite/") || warning.contains("\\.vite\\")
}

fn target_selection_mode_label(
    mode: patchhive_product_core::contract::TargetSelectionMode,
) -> &'static str {
    match mode {
        patchhive_product_core::contract::TargetSelectionMode::Direct => "direct",
        patchhive_product_core::contract::TargetSelectionMode::Discovery => "discovery",
    }
}

fn parse_target_selection_mode(
    value: &str,
) -> patchhive_product_core::contract::TargetSelectionMode {
    match value.trim() {
        "discovery" => patchhive_product_core::contract::TargetSelectionMode::Discovery,
        _ => patchhive_product_core::contract::TargetSelectionMode::Direct,
    }
}

#[cfg(test)]
mod tests {
    use super::{init_schema, normalize_summary, normalize_warnings};
    use rusqlite::Connection;

    #[test]
    fn legacy_refactor_scans_migrate_into_namespaced_storage() {
        let conn = Connection::open_in_memory().expect("in-memory db should open");
        conn.execute_batch(
            r#"
            CREATE TABLE scans (
              id TEXT PRIMARY KEY,
              created_at TEXT NOT NULL,
              repo_path TEXT NOT NULL,
              repo_name TEXT NOT NULL,
              summary TEXT NOT NULL,
              metrics_json TEXT NOT NULL,
              opportunities_json TEXT NOT NULL,
              warnings_json TEXT NOT NULL,
              trigger_type TEXT NOT NULL DEFAULT 'operator',
              schedule_name TEXT,
              target_selection_mode TEXT NOT NULL DEFAULT 'direct'
            );
            INSERT INTO scans (
              id, created_at, repo_path, repo_name, summary, metrics_json,
              opportunities_json, warnings_json, trigger_type, target_selection_mode
            ) VALUES (
              'legacy', '2026-07-19', '/repo', 'repo', 'summary', '{}',
              '[]', '[]', 'operator', 'direct'
            );
            "#,
        )
        .expect("schema should create");

        init_schema(&conn).expect("schema migration should succeed");
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM refactor_scout_scans", [], |row| {
                row.get(0)
            })
            .expect("migrated count should load");
        assert_eq!(count, 1);

        conn.execute(
            "UPDATE refactor_scout_scans SET summary = 'new summary' WHERE id = 'legacy'",
            [],
        )
        .expect("namespaced row should update");
        init_schema(&conn).expect("repeat migration should succeed");
        let summary: String = conn
            .query_row(
                "SELECT summary FROM refactor_scout_scans WHERE id = 'legacy'",
                [],
                |row| row.get(0),
            )
            .expect("updated row should load");
        assert_eq!(summary, "new summary");
    }

    #[test]
    fn signal_hive_scans_are_not_mistaken_for_legacy_refactor_data() {
        let conn = Connection::open_in_memory().expect("in-memory db should open");
        conn.execute_batch(
            r#"
            CREATE TABLE scans (
              id TEXT PRIMARY KEY,
              created_at TEXT NOT NULL,
              search_query TEXT NOT NULL,
              topics_json TEXT NOT NULL,
              languages_json TEXT NOT NULL,
              min_stars INTEGER NOT NULL,
              max_repos INTEGER NOT NULL,
              issues_per_repo INTEGER NOT NULL,
              stale_days INTEGER NOT NULL,
              total_repos INTEGER NOT NULL,
              total_signals INTEGER NOT NULL,
              top_repo TEXT NOT NULL
            );
            "#,
        )
        .expect("SignalHive fixture should create");

        init_schema(&conn).expect("shared schema should initialize");
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM refactor_scout_scans", [], |row| {
                row.get(0)
            })
            .expect("refactor count should load");
        assert_eq!(count, 0);
    }

    #[test]
    fn normalize_summary_collapses_legacy_double_period() {
        assert_eq!(
            normalize_summary("Strongest lead: extract helper..".into()),
            "Strongest lead: extract helper."
        );
    }

    #[test]
    fn normalize_warnings_drops_generated_vite_cache_noise() {
        let warnings = normalize_warnings(vec![
            "Skipped /repo/.vite/deps/react-dom_client.js because it is larger than 341 KB.".into(),
            "Scan stopped after 250 supported files.".into(),
        ]);

        assert_eq!(warnings, vec!["Scan stopped after 250 supported files."]);
    }
}
