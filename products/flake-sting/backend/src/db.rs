use anyhow::{Context, Result};
use once_cell::sync::Lazy;
use patchhive_product_core::history::{read_one, read_rows, read_saved, HistoryResult, Rows};
use patchhive_product_core::sqlite::{product_db_path, PooledSqliteConnection, SqlitePool};
use rusqlite::{params, Connection};

use crate::models::{
    compute_trend, FlakeScanResult, FlakeTrend, HistoryItem, OverviewCounts, OverviewPayload,
};

static DB_POOL: Lazy<SqlitePool> = Lazy::new(|| {
    SqlitePool::new(db_path(), "FlakeSting").with_pool_size_env("FLAKE_STING_DB_POOL_SIZE")
});

pub fn db_path() -> String {
    product_db_path("FLAKE_STING_DB_PATH", "flake-sting.db")
}

fn connect() -> Result<PooledSqliteConnection<'static>> {
    DB_POOL.get().context("Could not open FlakeSting database")
}

pub fn health_check() -> bool {
    connect().is_ok_and(|conn| patchhive_product_core::sqlite::schema_readable(&conn))
}

pub fn init_db() -> Result<()> {
    let conn = connect()?;
    patchhive_product_core::repo_policy::init_and_migrate(&conn, "flake-sting")?;
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS flake_scans (
          id TEXT PRIMARY KEY,
          repo TEXT NOT NULL,
          branch TEXT NOT NULL,
          workflow_name TEXT NOT NULL,
          summary TEXT NOT NULL,
          flaky_signals INTEGER NOT NULL,
          quarantine_candidates INTEGER NOT NULL,
          created_at TEXT NOT NULL,
          payload TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_flake_scans_created_at
        ON flake_scans(created_at DESC);

        CREATE INDEX IF NOT EXISTS idx_flake_scans_repo_created_at
        ON flake_scans(repo, created_at DESC);
        "#,
    )?;
    Ok(())
}

pub fn repository_allowed(
    repository: &str,
) -> Result<patchhive_product_core::repo_policy::Decision> {
    let conn = connect()?;
    patchhive_product_core::repo_policy::evaluate(&conn, repository, "flake-sting", "scan")
}

pub fn save_scan(scan: &FlakeScanResult) -> Result<()> {
    let conn = connect()?;
    let payload = serde_json::to_string(scan).context("Could not encode FlakeSting payload")?;
    conn.execute(
        r#"
        INSERT INTO flake_scans (
          id, repo, branch, workflow_name, summary, flaky_signals,
          quarantine_candidates, created_at, payload
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        "#,
        params![
            scan.id,
            scan.repo,
            scan.branch,
            scan.workflow_name,
            scan.summary,
            scan.metrics.flaky_signals,
            scan.metrics.quarantine_candidates,
            scan.created_at,
            payload,
        ],
    )
    .context("Could not persist FlakeSting scan")?;
    Ok(())
}

pub fn history(limit: usize) -> HistoryResult<Rows<HistoryItem>> {
    let conn = connect()?;
    read_rows(
        &conn,
        r#"
        SELECT id, repo, branch, workflow_name, summary,
               flaky_signals, quarantine_candidates, created_at, payload
        FROM flake_scans
        ORDER BY created_at DESC
        LIMIT ?1
        "#,
        [limit as i64],
        |row| {
            Ok(HistoryItem {
                id: row.get(0)?,
                repo: row.get(1)?,
                branch: row.get(2)?,
                workflow_name: row.get(3)?,
                summary: row.get(4)?,
                flaky_signals: row.get::<_, i64>(5)? as u32,
                quarantine_candidates: row.get::<_, i64>(6)? as u32,
                created_at: row.get(7)?,
                trend: trend(&conn, &serde_json::from_str(&row.get::<_, String>(8)?)?),
            })
        },
    )
}

pub fn get_scan(id: &str) -> HistoryResult<Option<FlakeScanResult>> {
    let conn = connect()?;
    let sql = "SELECT payload FROM flake_scans WHERE id = ?1 LIMIT 1";
    let Some(mut scan) = read_saved::<FlakeScanResult>(&conn, sql, [id])? else {
        return Ok(None);
    };
    scan.trend = trend(&conn, &scan);
    Ok(Some(scan))
}

pub fn overview_counts() -> HistoryResult<OverviewCounts> {
    let conn = connect()?;
    let counts = read_one(
        &conn,
        r#"
        SELECT
          COUNT(*) AS scans,
          COUNT(DISTINCT repo) AS repos,
          COALESCE(SUM(CAST(flaky_signals AS INTEGER)), 0) AS flaky_signals,
          COALESCE(SUM(CAST(quarantine_candidates AS INTEGER)), 0) AS quarantine_candidates
        FROM flake_scans
        "#,
        [],
        |row| {
            Ok(OverviewCounts {
                scans: row.get::<_, i64>(0)? as u32,
                repos: row.get::<_, i64>(1)? as u32,
                flaky_signals: row.get::<_, i64>(2)? as u32,
                quarantine_candidates: row.get::<_, i64>(3)? as u32,
            })
        },
    )?;
    Ok(counts.unwrap_or_default())
}

/// The overview, and how many of its latest entries could not be read.
pub fn overview() -> HistoryResult<(u32, OverviewPayload)> {
    let recent = history(6)?;
    let overview = OverviewPayload {
        product: "FlakeSting by PatchHive".into(),
        tagline: "Detect, isolate, and explain flaky CI patterns before unreliable checks erode team trust.".into(),
        counts: overview_counts()?,
        recent_scans: recent.items,
    };
    Ok((recent.unreadable, overview))
}

pub fn latest_comparable_scan(
    repo: &str,
    branch: &str,
    workflow_name: &str,
) -> Option<FlakeScanResult> {
    let conn = connect().ok()?;
    latest_comparable_scan_conn(&conn, repo, branch, workflow_name)
}

fn latest_comparable_scan_conn(
    conn: &Connection,
    repo: &str,
    branch: &str,
    workflow_name: &str,
) -> Option<FlakeScanResult> {
    read_saved(
        conn,
        r#"
            SELECT payload
            FROM flake_scans
            WHERE repo = ?1 AND branch = ?2 AND workflow_name = ?3
            ORDER BY created_at DESC
            LIMIT 1
            "#,
        params![repo, branch, workflow_name],
    )
    .ok()
    .flatten()
}

/// How this scan compares with the one before it. A scan without one has no trend.
fn trend(conn: &Connection, scan: &FlakeScanResult) -> Option<FlakeTrend> {
    let previous = previous_comparable_scan_before(
        conn,
        &scan.repo,
        &scan.branch,
        &scan.workflow_name,
        &scan.created_at,
    )?;
    compute_trend(scan, Some(&previous))
}

fn previous_comparable_scan_before(
    conn: &Connection,
    repo: &str,
    branch: &str,
    workflow_name: &str,
    created_at: &str,
) -> Option<FlakeScanResult> {
    read_saved(
        conn,
        r#"
            SELECT payload
            FROM flake_scans
            WHERE repo = ?1
              AND branch = ?2
              AND workflow_name = ?3
              AND created_at < ?4
            ORDER BY created_at DESC
            LIMIT 1
            "#,
        params![repo, branch, workflow_name, created_at],
    )
    .ok()
    .flatten()
}
