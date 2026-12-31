//! The changes that were reviewed before, so that a new lesson can be tried on them.

use std::collections::HashMap;

use anyhow::{Context, Result};
use patchhive_product_core::lesson_guard::LessonGuard;
use patchhive_product_core::trust_gate::{ReviewedChange, ReviewedChanges};
use rusqlite::{params, Connection};

use crate::{
    diff::parse_diff,
    failguard::incident_ref,
    guard::state_in_diff,
    models::{GitHubReviewContext, ReviewResult},
};

/// Every saved review holds a whole diff, so only the newest ones are read.
pub const REVIEW_LIMIT: usize = 500;

/// Groups the newest `limit` reviews of a repository into changes, newest first.
/// With a `guard`, each change says what it did to it.
pub fn reviewed_changes(
    conn: &Connection,
    repo: &str,
    limit: usize,
    guard: Option<&LessonGuard>,
) -> Result<ReviewedChanges> {
    let mut stmt = conn.prepare(
        "SELECT review_json FROM reviews WHERE repo = ?1 COLLATE NOCASE
         ORDER BY created_at DESC, rowid DESC LIMIT ?2",
    )?;
    let mut rows = stmt.query(params![repo, limit as i64 + 1])?;
    let mut found = ReviewedChanges::default();
    let mut positions = HashMap::new();
    let mut read = 0;
    while let Some(row) = rows.next().context("failed to read the saved reviews")? {
        if read == limit {
            found.older_left_out = true;
            break;
        }
        read += 1;
        let Ok(review) = serde_json::from_str::<ReviewResult>(&row.get::<_, String>(0)?) else {
            found.unreadable += 1;
            continue;
        };
        let incident_ref = incident_ref(&review);
        let paths = changed_paths(&review.diff);
        if let Some(position) = positions.get(&incident_ref) {
            let change: &mut ReviewedChange = &mut found.changes[*position];
            for path in paths {
                if !change.paths.contains(&path) && !change.earlier_paths.contains(&path) {
                    change.earlier_paths.push(path);
                }
            }
            continue;
        }
        positions.insert(incident_ref.clone(), found.changes.len());
        let guard_state = guard.map(|guard| state_in_diff(guard, &parse_diff(&review.diff)));
        let mut change = as_change(review, incident_ref, paths);
        change.guard_state = guard_state;
        found.changes.push(change);
    }
    Ok(found)
}

fn as_change(review: ReviewResult, incident_ref: String, paths: Vec<String>) -> ReviewedChange {
    let title = change_title(&review.ai_source, review.github.as_ref());
    let url = review
        .github
        .map(|github| github.pr_url)
        .unwrap_or_default();
    ReviewedChange {
        incident_ref,
        title,
        url,
        review_id: review.id,
        reviewed_at: review.created_at,
        recommendation: review.recommendation,
        paths,
        earlier_paths: Vec::new(),
        guard_state: None,
    }
}

pub fn change_title(ai_source: &str, github: Option<&GitHubReviewContext>) -> String {
    match github {
        Some(github) => format!("#{} {}", github.pr_number, github.pr_title)
            .trim()
            .to_string(),
        None if ai_source == "manual" => "Pasted diff".into(),
        None => format!("Diff from {ai_source}"),
    }
}

/// The same files a review asks RepoMemory about, with both names of a renamed one.
fn changed_paths(diff: &str) -> Vec<String> {
    parse_diff(diff)
        .iter()
        .flat_map(|patch| patch.paths().map(String::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{models::RepoRuleSet, review::review_diff, store};
    use patchhive_product_core::lesson_guard::GuardState;

    fn diff(path: &str) -> String {
        format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-old\n+new\n"
        )
    }

    async fn save(conn: &Connection, repo: &str, pr: Option<i64>, path: &str, minute: u32) {
        let github = pr.map(|number| {
            serde_json::from_value::<GitHubReviewContext>(serde_json::json!({
                "repo": repo, "pr_number": number, "pr_title": "Title",
                "pr_url": format!("https://github.com/{repo}/pull/{number}"),
            }))
            .unwrap()
        });
        let mut review = review_diff(
            &reqwest::Client::new(),
            repo,
            &diff(path),
            "test",
            RepoRuleSet::default(),
            "diff",
            github,
        )
        .await;
        review.created_at = format!("2026-01-01T00:{minute:02}:00+00:00");
        store::save_review(conn, &review).unwrap();
    }

    #[tokio::test]
    async fn reviews_of_one_change_are_grouped_and_the_latest_counts() {
        let conn = Connection::open_in_memory().unwrap();
        store::init(&conn).unwrap();
        save(&conn, "acme/app", Some(1), "docs/first.md", 1).await;
        save(&conn, "acme/app", Some(2), "docs/other.md", 2).await;
        save(&conn, "acme/app", Some(1), "docs/second.md", 3).await;
        save(&conn, "acme/app", None, "docs/pasted.md", 4).await;
        save(&conn, "acme/app", None, "docs/pasted.md", 5).await;
        save(&conn, "acme/elsewhere", None, "docs/x.md", 6).await;
        conn.execute(
            "INSERT INTO reviews SELECT 'broken', repo, created_at, ai_source, recommendation,
             risk_score, files_changed, summary, '{' FROM reviews LIMIT 1",
            [],
        )
        .unwrap();

        let found = reviewed_changes(&conn, "acme/app", 50, None).unwrap();
        assert!(!found.older_left_out);
        assert_eq!(found.unreadable, 1);
        let changes = &found.changes;
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0].paths, ["docs/pasted.md"]);
        assert!(changes[0].incident_ref.starts_with("diff:"));
        assert_eq!(changes[1].title, "#1 Title");
        assert_eq!(changes[1].url, changes[1].incident_ref);
        assert_eq!(changes[1].paths, ["docs/second.md"]);
        assert_eq!(changes[1].earlier_paths, ["docs/first.md"]);

        let guard = LessonGuard {
            path: "docs/pasted.md".into(),
            text: "the text of a test".into(),
            check: String::new(),
        };
        let guarded = reviewed_changes(&conn, "acme/app", 50, Some(&guard)).unwrap();
        let states = guarded.changes.iter().map(|change| change.guard_state);
        assert_eq!(
            states.collect::<Vec<_>>(),
            [
                Some(GuardState::Unread),
                Some(GuardState::Kept),
                Some(GuardState::Kept)
            ]
        );

        let newest = reviewed_changes(&conn, "acme/app", 2, None).unwrap();
        assert!(newest.older_left_out);
        assert_eq!(newest.changes.len(), 1);
    }
}
