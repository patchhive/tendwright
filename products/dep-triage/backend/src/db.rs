use anyhow::{Context, Result};
use once_cell::sync::Lazy;
use patchhive_product_core::history::{read_one, read_rows, read_saved, HistoryResult, Rows};
use patchhive_product_core::sqlite::{product_db_path, PooledSqliteConnection, SqlitePool};
use rusqlite::params;

use crate::models::{HistoryItem, OverviewCounts, OverviewPayload, TriageScanResult};

static DB_POOL: Lazy<SqlitePool> = Lazy::new(|| {
    SqlitePool::new(db_path(), "DepTriage").with_pool_size_env("DEP_TRIAGE_DB_POOL_SIZE")
});

pub fn db_path() -> String {
    product_db_path("DEP_TRIAGE_DB_PATH", "dep-triage.db")
}

fn connect() -> Result<PooledSqliteConnection<'static>> {
    DB_POOL.get().context("Could not open DepTriage database")
}

pub fn health_check() -> bool {
    connect().is_ok_and(|conn| patchhive_product_core::sqlite::schema_readable(&conn))
}

pub fn init_db() -> Result<()> {
    let conn = connect()?;
    patchhive_product_core::repo_policy::init_and_migrate(&conn, "dep-triage")?;
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS dep_triage_scans (
          id TEXT PRIMARY KEY,
          repo TEXT NOT NULL,
          summary TEXT NOT NULL,
          tracked_items INTEGER NOT NULL,
          update_now INTEGER NOT NULL,
          watch_count INTEGER NOT NULL,
          ignore_count INTEGER NOT NULL,
          created_at TEXT NOT NULL,
          payload TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_dep_triage_scans_created_at
        ON dep_triage_scans(created_at DESC);

        CREATE INDEX IF NOT EXISTS idx_dep_triage_scans_repo_created_at
        ON dep_triage_scans(repo, created_at DESC);
        "#,
    )?;
    Ok(())
}

pub fn repository_allowed(
    repository: &str,
) -> Result<patchhive_product_core::repo_policy::Decision> {
    let conn = connect()?;
    patchhive_product_core::repo_policy::evaluate(&conn, repository, "dep-triage", "scan")
}

pub fn save_scan(scan: &TriageScanResult) -> Result<()> {
    let conn = connect()?;
    let payload = serde_json::to_string(scan).context("Could not encode DepTriage payload")?;
    conn.execute(
        r#"
        INSERT INTO dep_triage_scans (
          id, repo, summary, tracked_items, update_now,
          watch_count, ignore_count, created_at, payload
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        "#,
        params![
            scan.id,
            scan.repo,
            scan.summary,
            scan.metrics.tracked_items,
            scan.metrics.update_now,
            scan.metrics.watch,
            scan.metrics.ignore_for_now,
            scan.created_at,
            payload,
        ],
    )
    .context("Could not persist DepTriage scan")?;
    Ok(())
}

pub fn history(limit: usize) -> HistoryResult<Rows<HistoryItem>> {
    let conn = connect()?;
    read_rows(
        &conn,
        r#"
        SELECT id, repo, summary, tracked_items, update_now,
               watch_count, ignore_count, created_at
        FROM dep_triage_scans
        ORDER BY created_at DESC
        LIMIT ?1
        "#,
        [limit as i64],
        |row| {
            Ok(HistoryItem {
                id: row.get(0)?,
                repo: row.get(1)?,
                summary: row.get(2)?,
                tracked_items: row.get::<_, i64>(3)? as u32,
                update_now: row.get::<_, i64>(4)? as u32,
                watch: row.get::<_, i64>(5)? as u32,
                ignore_for_now: row.get::<_, i64>(6)? as u32,
                created_at: row.get(7)?,
            })
        },
    )
}

pub fn get_scan(id: &str) -> HistoryResult<Option<TriageScanResult>> {
    let conn = connect()?;
    let sql = "SELECT payload FROM dep_triage_scans WHERE id = ?1 LIMIT 1";
    read_saved(&conn, sql, [id])
}

pub fn overview_counts() -> HistoryResult<OverviewCounts> {
    let conn = connect()?;
    let counts = read_one(
        &conn,
        r#"
        SELECT
          COUNT(*) AS scans,
          COUNT(DISTINCT repo) AS repos,
          COALESCE(SUM(CAST(tracked_items AS INTEGER)), 0) AS tracked_items,
          COALESCE(SUM(CAST(update_now AS INTEGER)), 0) AS update_now,
          COALESCE(SUM(CAST(watch_count AS INTEGER)), 0) AS watch_count,
          COALESCE(SUM(CAST(ignore_count AS INTEGER)), 0) AS ignore_count
        FROM dep_triage_scans
        "#,
        [],
        |row| {
            Ok(OverviewCounts {
                scans: row.get::<_, i64>(0)? as u32,
                repos: row.get::<_, i64>(1)? as u32,
                tracked_items: row.get::<_, i64>(2)? as u32,
                update_now: row.get::<_, i64>(3)? as u32,
                watch: row.get::<_, i64>(4)? as u32,
                ignore_for_now: row.get::<_, i64>(5)? as u32,
            })
        },
    )?;
    Ok(counts.unwrap_or_default())
}

/// The overview, and how many of its latest entries could not be read.
pub fn overview() -> HistoryResult<(u32, OverviewPayload)> {
    let recent = history(6)?;
    let overview = OverviewPayload {
        product: "DepTriage by PatchHive".into(),
        tagline: "Turn dependency noise into a queue teams can actually act on.".into(),
        counts: overview_counts()?,
        recent_scans: recent.items,
    };
    Ok((recent.unreadable, overview))
}
