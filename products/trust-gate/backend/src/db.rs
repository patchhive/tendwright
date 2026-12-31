use anyhow::{Context, Result};
use chrono::Utc;
use once_cell::sync::Lazy;
use patchhive_product_core::repo_policy;
pub use patchhive_product_core::scope_policy::normalize_repo_name;
use patchhive_product_core::sqlite::{product_db_path, PooledSqliteConnection, SqlitePool};
use rusqlite::{params, Connection, OptionalExtension};

use crate::models::{
    RepoRuleSet, ReportTemplateSet, ReviewHistoryItem, ReviewResult, SavedReportTemplateSet,
    SavedRuleSet,
};

static DB_POOL: Lazy<SqlitePool> = Lazy::new(|| {
    SqlitePool::new(db_path(), "TrustGate").with_pool_size_env("TRUSTGATE_DB_POOL_SIZE")
});

pub fn db_path() -> String {
    product_db_path("TRUST_DB_PATH", "trust-gate.db")
}

fn connect() -> Result<PooledSqliteConnection<'static>> {
    DB_POOL.get().context("failed to open TrustGate database")
}

pub fn health_check() -> bool {
    connect().is_ok_and(|conn| patchhive_product_core::sqlite::schema_readable(&conn))
}

pub fn init_db() -> Result<()> {
    let conn = connect()?;
    repo_policy::init_and_migrate(&conn, "trust-gate")?;
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS rule_sets (
          repo TEXT PRIMARY KEY,
          rules_json TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS report_templates (
          repo TEXT PRIMARY KEY,
          templates_json TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS reviews (
          id TEXT PRIMARY KEY,
          repo TEXT NOT NULL,
          created_at TEXT NOT NULL,
          ai_source TEXT NOT NULL,
          recommendation TEXT NOT NULL,
          risk_score INTEGER NOT NULL,
          files_changed INTEGER NOT NULL,
          summary TEXT NOT NULL,
          review_json TEXT NOT NULL
        );
        "#,
    )
    .context("failed to initialize TrustGate schema")?;
    ignore_repo_case(&conn).context("failed to merge TrustGate repository spellings")
}

/// GitHub ignores case in repository names, and older versions saved them as typed. When
/// one repository was saved under two spellings, the newest rules and templates are kept.
fn ignore_repo_case(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
        BEGIN IMMEDIATE;
        DELETE FROM rule_sets WHERE EXISTS (
          SELECT 1 FROM rule_sets other
          WHERE lower(other.repo) = lower(rule_sets.repo)
            AND (other.updated_at, other.rowid) > (rule_sets.updated_at, rule_sets.rowid));
        DELETE FROM report_templates WHERE EXISTS (
          SELECT 1 FROM report_templates other
          WHERE lower(other.repo) = lower(report_templates.repo)
            AND (other.updated_at, other.rowid)
              > (report_templates.updated_at, report_templates.rowid));
        UPDATE rule_sets
          SET repo = lower(repo), rules_json =
            CASE WHEN json_valid(rules_json) THEN json_set(rules_json, '$.repo', lower(repo)) ELSE rules_json END
          WHERE repo <> lower(repo);
        UPDATE report_templates
          SET repo = lower(repo), templates_json =
            CASE WHEN json_valid(templates_json) THEN json_set(templates_json, '$.repo', lower(repo)) ELSE templates_json END
          WHERE repo <> lower(repo);
        UPDATE reviews SET repo = lower(repo) WHERE repo <> lower(repo);
        COMMIT;
        "#,
    )
}

pub fn repo_scope_policy() -> Result<patchhive_product_core::scope_policy::RepoScopePolicy> {
    let conn = connect()?;
    repo_policy::scope_policy(&conn)
}

pub fn save_rules(repo: &str, rules: &RepoRuleSet) -> Result<()> {
    let conn = connect()?;
    let now = Utc::now().to_rfc3339();
    let rules_json = serde_json::to_string(rules).context("failed to serialize rule set")?;

    conn.execute(
        r#"
        INSERT INTO rule_sets (repo, rules_json, created_at, updated_at)
        VALUES (?1, ?2, ?3, ?4)
        ON CONFLICT(repo) DO UPDATE SET
          rules_json = excluded.rules_json,
          updated_at = excluded.updated_at
        "#,
        params![repo, rules_json, now, now],
    )
    .context("failed to save TrustGate rule set")?;

    Ok(())
}

pub fn list_rules() -> Result<Vec<SavedRuleSet>> {
    let conn = connect()?;
    let mut stmt = conn.prepare(
        "SELECT repo, rules_json, created_at, updated_at FROM rule_sets ORDER BY updated_at DESC",
    )?;

    let rows = stmt.query_map([], |row| {
        let repo: String = row.get(0)?;
        let rules_json: String = row.get(1)?;
        let created_at: String = row.get(2)?;
        let updated_at: String = row.get(3)?;
        Ok((repo, rules_json, created_at, updated_at))
    })?;

    rows.into_iter()
        .map(|row| {
            let (repo, rules_json, created_at, updated_at) = row?;
            let rules = serde_json::from_str::<RepoRuleSet>(&rules_json)
                .context("failed to parse rule set")?;
            Ok(SavedRuleSet {
                repo,
                rules,
                created_at,
                updated_at,
            })
        })
        .collect()
}

pub fn get_rules(repo: &str) -> Result<Option<RepoRuleSet>> {
    let conn = connect()?;
    let rules_json: Option<String> = conn
        .query_row(
            "SELECT rules_json FROM rule_sets WHERE repo = ?1",
            params![repo],
            |row| row.get(0),
        )
        .optional()?;

    rules_json
        .map(|value| {
            serde_json::from_str::<RepoRuleSet>(&value).context("failed to parse rule set")
        })
        .transpose()
}

pub fn delete_rules(repo: &str) -> Result<()> {
    let conn = connect()?;
    conn.execute("DELETE FROM rule_sets WHERE repo = ?1", params![repo])
        .context("failed to delete TrustGate rule set")?;
    Ok(())
}

pub fn save_report_templates(repo: &str, templates: &ReportTemplateSet) -> Result<()> {
    let conn = connect()?;
    let now = Utc::now().to_rfc3339();
    let templates_json =
        serde_json::to_string(templates).context("failed to serialize report template set")?;

    conn.execute(
        r#"
        INSERT INTO report_templates (repo, templates_json, created_at, updated_at)
        VALUES (?1, ?2, ?3, ?4)
        ON CONFLICT(repo) DO UPDATE SET
          templates_json = excluded.templates_json,
          updated_at = excluded.updated_at
        "#,
        params![repo, templates_json, now, now],
    )
    .context("failed to save TrustGate report templates")?;

    Ok(())
}

pub fn list_report_templates() -> Result<Vec<SavedReportTemplateSet>> {
    let conn = connect()?;
    let mut stmt = conn.prepare(
        "SELECT repo, templates_json, created_at, updated_at FROM report_templates ORDER BY updated_at DESC",
    )?;

    let rows = stmt.query_map([], |row| {
        let repo: String = row.get(0)?;
        let templates_json: String = row.get(1)?;
        let created_at: String = row.get(2)?;
        let updated_at: String = row.get(3)?;
        Ok((repo, templates_json, created_at, updated_at))
    })?;

    rows.into_iter()
        .map(|row| {
            let (repo, templates_json, created_at, updated_at) = row?;
            let templates = serde_json::from_str::<ReportTemplateSet>(&templates_json)
                .context("failed to parse report template set")?;
            Ok(SavedReportTemplateSet {
                repo,
                templates,
                created_at,
                updated_at,
            })
        })
        .collect()
}

pub fn get_report_templates(repo: &str) -> Result<Option<ReportTemplateSet>> {
    let conn = connect()?;
    let templates_json: Option<String> = conn
        .query_row(
            "SELECT templates_json FROM report_templates WHERE repo = ?1",
            params![repo],
            |row| row.get(0),
        )
        .optional()?;

    templates_json
        .map(|value| {
            serde_json::from_str::<ReportTemplateSet>(&value)
                .context("failed to parse report template set")
        })
        .transpose()
}

pub fn delete_report_templates(repo: &str) -> Result<()> {
    let conn = connect()?;
    conn.execute(
        "DELETE FROM report_templates WHERE repo = ?1",
        params![repo],
    )
    .context("failed to delete TrustGate report template set")?;
    Ok(())
}

pub fn save_review(review: &ReviewResult) -> Result<()> {
    let conn = connect()?;
    let review_json = serde_json::to_string(review).context("failed to serialize review")?;

    conn.execute(
        r#"
        INSERT INTO reviews (
          id, repo, created_at, ai_source, recommendation, risk_score, files_changed, summary, review_json
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        "#,
        params![
            review.id,
            review.repo,
            review.created_at,
            review.ai_source,
            review.recommendation,
            i64::from(review.risk_score),
            i64::from(review.metrics.files_changed),
            review.summary,
            review_json
        ],
    )
    .context("failed to save TrustGate review")?;

    Ok(())
}

pub fn list_reviews() -> Result<Vec<ReviewHistoryItem>> {
    let conn = connect()?;
    let mut stmt = conn.prepare(
        r#"
        SELECT id, created_at, repo, ai_source, recommendation, risk_score, files_changed, summary, review_json
        FROM reviews
        ORDER BY created_at DESC
        "#,
    )?;

    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, i64>(5)? as u32,
            row.get::<_, i64>(6)? as u32,
            row.get::<_, String>(7)?,
            row.get::<_, String>(8)?,
        ))
    })?;

    rows.into_iter()
        .map(|row| {
            let (
                id,
                created_at,
                repo,
                ai_source,
                recommendation,
                risk_score,
                files_changed,
                summary,
                review_json,
            ) = row?;

            let parsed = serde_json::from_str::<ReviewResult>(&review_json).ok();
            let source_kind = parsed
                .as_ref()
                .map(|review| review.source_kind.clone())
                .unwrap_or_else(|| "manual".into());
            let pr_number = parsed
                .as_ref()
                .and_then(|review| review.github.as_ref().map(|github| github.pr_number));

            Ok::<ReviewHistoryItem, rusqlite::Error>(ReviewHistoryItem {
                id,
                created_at,
                repo,
                ai_source,
                recommendation,
                risk_score,
                files_changed,
                summary,
                source_kind,
                pr_number,
            })
        })
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("failed to list TrustGate reviews")
}

pub fn get_review(id: &str) -> Result<Option<ReviewResult>> {
    let conn = connect()?;
    let review_json: Option<String> = conn
        .query_row(
            "SELECT review_json FROM reviews WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;

    review_json
        .map(|value| serde_json::from_str::<ReviewResult>(&value).context("failed to parse review"))
        .transpose()
}

pub fn review_count() -> usize {
    connect()
        .ok()
        .and_then(|conn| {
            conn.query_row("SELECT COUNT(*) FROM reviews", [], |row| {
                row.get::<_, i64>(0)
            })
            .ok()
        })
        .unwrap_or(0) as usize
}

pub fn rule_count() -> usize {
    connect()
        .ok()
        .and_then(|conn| {
            conn.query_row("SELECT COUNT(*) FROM rule_sets", [], |row| {
                row.get::<_, i64>(0)
            })
            .ok()
        })
        .unwrap_or(0) as usize
}

pub fn template_count() -> usize {
    connect()
        .ok()
        .and_then(|conn| {
            conn.query_row("SELECT COUNT(*) FROM report_templates", [], |row| {
                row.get::<_, i64>(0)
            })
            .ok()
        })
        .unwrap_or(0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_saved_under_another_spelling_still_apply() {
        let path = std::env::temp_dir().join(format!("trust-gate-{}.db", uuid::Uuid::new_v4()));
        std::env::set_var("TRUST_DB_PATH", &path);
        init_db().unwrap();
        let save = |repo: &str, max_files: u32, updated_at: &str| {
            save_rules(
                repo,
                &RepoRuleSet {
                    repo: repo.into(),
                    max_files,
                    ..RepoRuleSet::default()
                },
            )
            .unwrap();
            save_report_templates(
                repo,
                &ReportTemplateSet {
                    repo: repo.into(),
                    comment_template: format!("limit {max_files}"),
                    ..ReportTemplateSet::default()
                },
            )
            .unwrap();
            for table in ["rule_sets", "report_templates"] {
                connect()
                    .unwrap()
                    .execute(
                        &format!("UPDATE {table} SET updated_at = ?2 WHERE repo = ?1"),
                        [repo, updated_at],
                    )
                    .unwrap();
            }
        };
        save("Acme/App", 7, "2026-01-01T00:00:00+00:00");
        save("Two/Names", 9, "2026-02-01T00:00:00+00:00");
        save("two/names", 3, "2026-01-01T00:00:00+00:00");

        for _ in 0..2 {
            init_db().unwrap();
            for (typed, max_files) in [("ACME/app", 7), ("Two/names", 9)] {
                let repo = normalize_repo_name(typed).unwrap();
                let rules = get_rules(&repo).unwrap().unwrap();
                assert_eq!(
                    (rules.repo.as_str(), rules.max_files),
                    (repo.as_str(), max_files)
                );
                let templates = get_report_templates(&repo).unwrap().unwrap();
                assert_eq!(templates.repo, repo);
                assert_eq!(templates.comment_template, format!("limit {max_files}"));
            }
            assert_eq!((list_rules().unwrap().len(), template_count()), (2, 2));
        }
    }
}
