use anyhow::{Context, Result};
use once_cell::sync::Lazy;
use patchhive_product_core::branding::append_product_signature;
use patchhive_product_core::history::{read_one, read_rows, read_saved, HistoryResult, Rows};
use patchhive_product_core::sqlite::{product_db_path, PooledSqliteConnection, SqlitePool};
use rusqlite::params;

use crate::models::{HistoryItem, MergeAssessment, OverviewCounts, OverviewPayload};

static DB_POOL: Lazy<SqlitePool> = Lazy::new(|| {
    SqlitePool::new(db_path(), "MergeKeeper").with_pool_size_env("MERGE_KEEPER_DB_POOL_SIZE")
});

pub fn db_path() -> String {
    product_db_path("MERGE_KEEPER_DB_PATH", "merge-keeper.db")
}

fn connect() -> Result<PooledSqliteConnection<'static>> {
    DB_POOL.get().context("Could not open MergeKeeper database")
}

pub fn health_check() -> bool {
    connect().is_ok_and(|conn| patchhive_product_core::sqlite::schema_readable(&conn))
}

pub fn init_db() -> Result<()> {
    let conn = connect()?;
    patchhive_product_core::repo_policy::init_and_migrate(&conn, "merge-keeper")?;
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS merge_runs (
          id TEXT PRIMARY KEY,
          repo TEXT NOT NULL,
          pr_number INTEGER NOT NULL,
          pr_title TEXT NOT NULL,
          pr_url TEXT NOT NULL,
          readiness TEXT NOT NULL,
          summary TEXT NOT NULL,
          blockers_count INTEGER NOT NULL,
          warnings_count INTEGER NOT NULL,
          approvals_count INTEGER NOT NULL,
          failing_checks_count INTEGER NOT NULL,
          pending_checks_count INTEGER NOT NULL,
          created_at TEXT NOT NULL,
          payload TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_merge_runs_created_at
        ON merge_runs(created_at DESC);

        CREATE INDEX IF NOT EXISTS idx_merge_runs_repo_created_at
        ON merge_runs(repo, created_at DESC);
        "#,
    )?;
    Ok(())
}

pub fn repository_allowed(
    repository: &str,
) -> Result<patchhive_product_core::repo_policy::Decision> {
    let conn = connect()?;
    patchhive_product_core::repo_policy::evaluate(&conn, repository, "merge-keeper", "assess")
}

pub fn save_assessment(assessment: &MergeAssessment) -> Result<()> {
    let conn = connect()?;
    let payload =
        serde_json::to_string(assessment).context("Could not encode MergeKeeper payload")?;
    conn.execute(
        r#"
        INSERT INTO merge_runs (
          id, repo, pr_number, pr_title, pr_url, readiness, summary,
          blockers_count, warnings_count, approvals_count,
          failing_checks_count, pending_checks_count, created_at, payload
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
        "#,
        params![
            assessment.id,
            assessment.repo,
            assessment.pr_number,
            assessment.pr_title,
            assessment.pr_url,
            assessment.readiness,
            assessment.summary,
            assessment.blockers.len() as i64,
            assessment.warnings.len() as i64,
            assessment.metrics.approvals,
            assessment.metrics.failing_checks,
            assessment.metrics.pending_checks,
            assessment.created_at,
            payload,
        ],
    )
    .context("Could not persist MergeKeeper run")?;
    Ok(())
}

pub fn history(limit: usize) -> HistoryResult<Rows<HistoryItem>> {
    let conn = connect()?;
    read_rows(
        &conn,
        r#"
        SELECT id, repo, pr_number, pr_title, readiness, summary,
               blockers_count, warnings_count, approvals_count,
               failing_checks_count, pending_checks_count, created_at
        FROM merge_runs
        ORDER BY created_at DESC
        LIMIT ?1
        "#,
        [limit as i64],
        |row| {
            Ok(HistoryItem {
                id: row.get(0)?,
                repo: row.get(1)?,
                pr_number: row.get(2)?,
                pr_title: row.get(3)?,
                readiness: row.get(4)?,
                summary: row.get(5)?,
                blockers_count: row.get::<_, i64>(6)? as u32,
                warnings_count: row.get::<_, i64>(7)? as u32,
                approvals_count: row.get::<_, i64>(8)? as u32,
                failing_checks_count: row.get::<_, i64>(9)? as u32,
                pending_checks_count: row.get::<_, i64>(10)? as u32,
                created_at: row.get(11)?,
            })
        },
    )
}

pub fn get_assessment(id: &str) -> HistoryResult<Option<MergeAssessment>> {
    let conn = connect()?;
    let sql = "SELECT payload FROM merge_runs WHERE id = ?1 LIMIT 1";
    let mut assessment = read_saved::<MergeAssessment>(&conn, sql, [id])?;
    if let Some(report) = assessment
        .as_mut()
        .and_then(|saved| saved.github_report.as_mut())
    {
        report.report_markdown = append_product_signature(&report.report_markdown, "MergeKeeper");
    }
    Ok(assessment)
}

/// The last assessment of a pull request that MergeKeeper tried to publish.
pub fn last_published(repo: &str, pr_number: i64) -> Option<MergeAssessment> {
    let payload = connect()
        .ok()?
        .query_row(
            r#"
            SELECT payload FROM merge_runs
            WHERE repo = ?1 AND pr_number = ?2
              AND json_extract(payload, '$.github_report.attempted')
            ORDER BY rowid DESC LIMIT 1
            "#,
            params![repo, pr_number],
            |row| row.get::<_, String>(0),
        )
        .ok()?;
    serde_json::from_str(&payload).ok()
}

pub fn report_publish_verified() -> bool {
    let Ok(conn) = connect() else {
        return false;
    };
    let mut stmt =
        match conn.prepare("SELECT payload FROM merge_runs ORDER BY created_at DESC LIMIT 100") {
            Ok(stmt) => stmt,
            Err(_) => return false,
        };
    let rows = match stmt.query_map([], |row| row.get::<_, String>(0)) {
        Ok(rows) => rows,
        Err(_) => return false,
    };

    for payload in rows.flatten() {
        let verified = serde_json::from_str::<MergeAssessment>(&payload)
            .ok()
            .and_then(|assessment| assessment.github_report)
            .is_some_and(|report| report.is_complete_delivery());
        if verified {
            return true;
        }
    }
    false
}

pub fn overview_counts() -> HistoryResult<OverviewCounts> {
    let conn = connect()?;
    let counts = read_one(
        &conn,
        r#"
        SELECT
          COUNT(*) AS runs,
          COUNT(DISTINCT repo) AS repos,
          COALESCE(SUM(CASE WHEN readiness = 'ready' THEN 1 ELSE 0 END), 0) AS ready_runs,
          COALESCE(SUM(CASE WHEN readiness = 'blocked' THEN 1 ELSE 0 END), 0) AS blocked_runs,
          COALESCE(SUM(CASE WHEN readiness = 'hold' THEN 1 ELSE 0 END), 0) AS hold_runs
        FROM merge_runs
        "#,
        [],
        |row| {
            Ok(OverviewCounts {
                runs: row.get::<_, i64>(0)? as u32,
                repos: row.get::<_, i64>(1)? as u32,
                ready_runs: row.get::<_, i64>(2)? as u32,
                blocked_runs: row.get::<_, i64>(3)? as u32,
                hold_runs: row.get::<_, i64>(4)? as u32,
            })
        },
    )?;
    Ok(counts.unwrap_or_default())
}

/// The overview, and how many of its latest entries could not be read.
pub fn overview() -> HistoryResult<(u32, OverviewPayload)> {
    let recent = history(6)?;
    let overview = OverviewPayload {
        product: "MergeKeeper by PatchHive".into(),
        tagline: "Read GitHub merge pressure and turn it into a clean readiness call before a PR turns into merge roulette.".into(),
        counts: overview_counts()?,
        recent_runs: recent.items,
    };
    Ok((recent.unreadable, overview))
}
