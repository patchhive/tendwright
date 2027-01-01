use anyhow::{Context, Result};
use once_cell::sync::Lazy;
use patchhive_product_core::history::{read_one, read_rows, read_saved, HistoryResult, Rows};
use patchhive_product_core::sqlite::{product_db_path, PooledSqliteConnection, SqlitePool};
use rusqlite::params;

use crate::models::{HistoryItem, OverviewCounts, OverviewPayload, VulnScanResult};

static DB_POOL: Lazy<SqlitePool> = Lazy::new(|| {
    SqlitePool::new(db_path(), "VulnTriage").with_pool_size_env("VULN_TRIAGE_DB_POOL_SIZE")
});

pub fn db_path() -> String {
    product_db_path("VULN_TRIAGE_DB_PATH", "vuln-triage.db")
}

fn connect() -> Result<PooledSqliteConnection<'static>> {
    DB_POOL.get().context("Could not open VulnTriage database")
}

pub fn health_check() -> bool {
    connect().is_ok_and(|conn| patchhive_product_core::sqlite::schema_readable(&conn))
}

pub fn init_db() -> Result<()> {
    let conn = connect()?;
    patchhive_product_core::repo_policy::init_and_migrate(&conn, "vuln-triage")?;
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS vuln_triage_scans (
          id TEXT PRIMARY KEY,
          repo TEXT NOT NULL,
          summary TEXT NOT NULL,
          tracked_findings INTEGER NOT NULL,
          fix_now INTEGER NOT NULL,
          plan_next INTEGER NOT NULL,
          watch_count INTEGER NOT NULL,
          created_at TEXT NOT NULL,
          payload TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_vuln_triage_scans_created_at
        ON vuln_triage_scans(created_at DESC);

        CREATE INDEX IF NOT EXISTS idx_vuln_triage_scans_repo_created_at
        ON vuln_triage_scans(repo, created_at DESC);
        "#,
    )?;
    Ok(())
}

pub fn repository_allowed(
    repository: &str,
) -> Result<patchhive_product_core::repo_policy::Decision> {
    let conn = connect()?;
    patchhive_product_core::repo_policy::evaluate(&conn, repository, "vuln-triage", "scan")
}

pub fn save_scan(scan: &VulnScanResult) -> Result<()> {
    let conn = connect()?;
    let payload = serde_json::to_string(scan).context("Could not encode VulnTriage payload")?;
    conn.execute(
        r#"
        INSERT INTO vuln_triage_scans (
          id, repo, summary, tracked_findings, fix_now,
          plan_next, watch_count, created_at, payload
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        "#,
        params![
            scan.id,
            scan.repo,
            scan.summary,
            scan.metrics.tracked_findings,
            scan.metrics.fix_now,
            scan.metrics.plan_next,
            scan.metrics.watch,
            scan.created_at,
            payload,
        ],
    )
    .context("Could not persist VulnTriage scan")?;
    Ok(())
}

pub fn history(limit: usize) -> HistoryResult<Rows<HistoryItem>> {
    let conn = connect()?;
    read_rows(
        &conn,
        r#"
        SELECT id, repo, summary, tracked_findings, fix_now,
               plan_next, watch_count, created_at, payload
        FROM vuln_triage_scans
        ORDER BY created_at DESC
        LIMIT ?1
        "#,
        [limit as i64],
        |row| {
            let payload: String = row.get(8)?;
            let VulnScanResult { metrics, feeds, .. } =
                serde_json::from_str::<VulnScanResult>(&payload)?.with_known_feeds();
            Ok(HistoryItem {
                id: row.get(0)?,
                repo: row.get(1)?,
                summary: row.get(2)?,
                tracked_findings: row.get::<_, i64>(3)? as u32,
                fix_now: row.get::<_, i64>(4)? as u32,
                plan_next: row.get::<_, i64>(5)? as u32,
                watch: row.get::<_, i64>(6)? as u32,
                code_scanning_alerts: metrics.code_scanning_alerts,
                dependency_alerts: metrics.dependency_alerts,
                runtime_scoped: metrics.runtime_scoped,
                owner_scoped: metrics.owner_scoped,
                feeds,
                created_at: row.get(7)?,
            })
        },
    )
}

pub fn get_scan(id: &str) -> HistoryResult<Option<VulnScanResult>> {
    let conn = connect()?;
    let sql = "SELECT payload FROM vuln_triage_scans WHERE id = ?1 LIMIT 1";
    Ok(read_saved::<VulnScanResult>(&conn, sql, [id])?.map(VulnScanResult::with_known_feeds))
}

pub fn overview_counts() -> HistoryResult<OverviewCounts> {
    let conn = connect()?;
    let counts = read_one(
        &conn,
        r#"
        SELECT
          COUNT(*) AS scans,
          COUNT(DISTINCT repo) AS repos,
          COALESCE(SUM(CAST(tracked_findings AS INTEGER)), 0) AS tracked_findings,
          COALESCE(SUM(CAST(fix_now AS INTEGER)), 0) AS fix_now,
          COALESCE(SUM(CAST(plan_next AS INTEGER)), 0) AS plan_next,
          COALESCE(SUM(CAST(watch_count AS INTEGER)), 0) AS watch_count
        FROM vuln_triage_scans
        "#,
        [],
        |row| {
            Ok(OverviewCounts {
                scans: row.get::<_, i64>(0)? as u32,
                repos: row.get::<_, i64>(1)? as u32,
                tracked_findings: row.get::<_, i64>(2)? as u32,
                fix_now: row.get::<_, i64>(3)? as u32,
                plan_next: row.get::<_, i64>(4)? as u32,
                watch: row.get::<_, i64>(5)? as u32,
            })
        },
    )?;
    Ok(counts.unwrap_or_default())
}

/// The overview, and how many of its latest entries could not be read.
pub fn overview() -> HistoryResult<(u32, OverviewPayload)> {
    let recent = history(6)?;
    let overview = OverviewPayload {
        product: "VulnTriage by PatchHive".into(),
        tagline: "Turn vulnerability alerts into ranked engineering work.".into(),
        counts: overview_counts()?,
        recent_scans: recent.items,
    };
    Ok((recent.unreadable, overview))
}
