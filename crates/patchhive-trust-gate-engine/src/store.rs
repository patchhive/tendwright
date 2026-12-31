//! Saved rules and reviews.
//!
//! Every product that reviews uses the same tables, so rules and reviews that RepoReaper saved
//! alone are there when the same database is opened by TrustGate.

use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};

use crate::models::{RepoRuleSet, ReviewResult, SavedRuleSet};

pub fn init(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS rule_sets (
          repo TEXT PRIMARY KEY,
          rules_json TEXT NOT NULL,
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
    .context("failed to initialize the review tables")
}

pub fn save_rules(conn: &Connection, repo: &str, rules: &RepoRuleSet) -> Result<()> {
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

pub fn list_rules(conn: &Connection) -> Result<Vec<SavedRuleSet>> {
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
                .with_context(|| format!("failed to parse the rule set of {repo}"))?;
            Ok(SavedRuleSet {
                repo,
                rules,
                created_at,
                updated_at,
            })
        })
        .collect()
}

pub fn get_rules(conn: &Connection, repo: &str) -> Result<Option<RepoRuleSet>> {
    let rules_json: Option<String> = conn
        .query_row(
            "SELECT rules_json FROM rule_sets WHERE repo = ?1 COLLATE NOCASE
             ORDER BY updated_at DESC LIMIT 1",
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

pub fn delete_rules(conn: &Connection, repo: &str) -> Result<()> {
    conn.execute("DELETE FROM rule_sets WHERE repo = ?1", params![repo])
        .context("failed to delete TrustGate rule set")?;
    Ok(())
}

pub fn save_review(conn: &Connection, review: &ReviewResult) -> Result<()> {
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

pub fn get_review(conn: &Connection, id: &str) -> Result<Option<ReviewResult>> {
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
