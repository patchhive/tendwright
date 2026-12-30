use anyhow::{Context, Result};
use once_cell::sync::Lazy;
use patchhive_product_core::sqlite::{product_db_path, PooledSqliteConnection, SqlitePool};
use rusqlite::{params, OptionalExtension};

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

pub fn history(limit: usize) -> Vec<HistoryItem> {
    let Ok(conn) = connect() else {
        return Vec::new();
    };

    let mut stmt = match conn.prepare(
        r#"
        SELECT id, repo, summary, tracked_items, update_now,
               watch_count, ignore_count, created_at
        FROM dep_triage_scans
        ORDER BY created_at DESC
        LIMIT ?1
        "#,
    ) {
        Ok(stmt) => stmt,
        Err(_) => return Vec::new(),
    };

    stmt.query_map([limit as i64], |row| {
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
    })
    .map(|rows| rows.flatten().collect())
    .unwrap_or_default()
}

pub fn get_scan(id: &str) -> Option<TriageScanResult> {
    let conn = connect().ok()?;
    let payload = conn
        .query_row(
            "SELECT payload FROM dep_triage_scans WHERE id = ?1 LIMIT 1",
            [id],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()?;

    serde_json::from_str(&payload).ok()
}

pub fn overview_counts() -> OverviewCounts {
    let Ok(conn) = connect() else {
        return OverviewCounts::default();
    };

    conn.query_row(
        r#"
        SELECT
          COUNT(*) AS scans,
          COUNT(DISTINCT repo) AS repos,
          COALESCE(SUM(tracked_items), 0) AS tracked_items,
          COALESCE(SUM(update_now), 0) AS update_now,
          COALESCE(SUM(watch_count), 0) AS watch_count,
          COALESCE(SUM(ignore_count), 0) AS ignore_count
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
    )
    .unwrap_or_default()
}

pub fn overview() -> OverviewPayload {
    OverviewPayload {
        product: "DepTriage by PatchHive".into(),
        tagline: "Turn dependency noise into a queue teams can actually act on.".into(),
        counts: overview_counts(),
        recent_scans: history(6),
    }
}
