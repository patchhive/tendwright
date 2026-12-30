//! Issues that RepoReaper could not fix, so that the next hunt does not pay for the same failure.

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::{
    agents::ai_was_unavailable,
    db,
    github::{gh_issue_comments, is_managed_comment},
    pipeline::persist_run_phase,
};

/// How long a hunt leaves such an issue alone if nobody touches it.
const RETRY_AFTER: Duration = Duration::days(7);

fn hash(value: impl Hash) -> String {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// The title and the whole body, of which a hunt keeps only the start.
pub fn text_version(issue: &Value) -> String {
    hash((issue["title"].as_str(), issue["body"].as_str()))
}

/// What people have said on the issue so far, without the comment that `bot` keeps there.
/// GitHub's own `updated_at` can't tell, because that comment moves it too.
pub async fn issue_version(
    http: &reqwest::Client,
    issue: &Value,
    bot: &str,
    token: Option<&str>,
) -> Result<String> {
    let repo = issue["repo"].as_str().unwrap_or("");
    let number = issue["number"].as_i64().unwrap_or(0);
    let comments = gh_issue_comments(http, repo, number, token).await?;
    let said = comments
        .iter()
        .filter(|comment| !is_managed_comment(comment, bot))
        .map(|comment| (comment["id"].as_i64(), comment["body"].as_str()))
        .collect::<Vec<_>>();
    let version = hash((issue["text_version"].as_str(), said));
    Ok(format!("{bot}:{version}"))
}

/// Remember an attempt that failed on the issue itself. After an outage, a spent budget or a
/// refusal by a policy, the next hunt may well do better.
pub async fn remember(attempt_id: &str, version: Option<&str>, reason: &str) {
    let failed = matches!(
        reason,
        "no_patch"
            | "patch_error"
            | "no_changes"
            | "smith_rejected"
            | "smith_patch_error"
            | "smith_review_failed"
            | "trust_gate_blocked"
    ) || reason.starts_with("confidence_");
    let Some(version) = version.filter(|_| failed && !ai_was_unavailable()) else {
        return;
    };
    let what = format!("what the issue said at attempt {attempt_id}");
    let _ = db::save(&what, || db::remember_failed_issue(attempt_id, version)).await;
}

/// Take the issues that failed lately and have not changed out of `issues`, and say why, also
/// in the run's history.
pub async fn hold_unchanged(
    http: &reqwest::Client,
    issues: &mut Vec<Value>,
    run_id: &str,
) -> Vec<Value> {
    let mut held = Vec::new();
    for mut issue in std::mem::take(issues) {
        match reason_to_wait(http, &issue).await {
            Some(reason) => {
                let name = issue["url"].as_str().unwrap_or("an issue");
                persist_run_phase(run_id, "discover", &format!("Skipped {name}. {reason}"));
                issue["status"] = json!("held");
                issue["eligibility_reason"] = json!(reason);
                held.push(issue);
            }
            None => issues.push(issue),
        }
    }
    held
}

async fn reason_to_wait(http: &reqwest::Client, issue: &Value) -> Option<String> {
    let repo = issue["repo"].as_str()?;
    let (version, failed_at) = db::last_failed_issue(repo, issue["number"].as_i64()?)
        .await
        .unwrap_or_else(|error| {
            tracing::warn!(repo, "could not read earlier failures: {error:#}");
            None
        })?;
    let failed_at = DateTime::parse_from_rfc3339(&failed_at).ok()?.to_utc();
    let retry_at = failed_at + RETRY_AFTER;
    if retry_at <= Utc::now() {
        return None;
    }
    let failed_on = failed_at.date_naive();
    let (bot, _) = version.split_once(':')?;
    match issue_version(http, issue, bot, None).await {
        Ok(now) if now != version => None,
        Ok(_) => Some(format!(
            "RepoReaper could not fix this on {failed_on}, and nobody has edited the issue or commented since. Hunts try again after {}, or as soon as somebody does. To try now, run RepoReaper on {repo} as the target repository.",
            retry_at.date_naive()
        )),
        Err(error) => Some(format!(
            "RepoReaper could not fix this on {failed_on}, and could not check whether it has changed since, so this hunt leaves it alone: {error}"
        )),
    }
}
