//! How a run ends. Every stream closes with one `done` event that says what really happened,
//! because HiveCore believes nothing else.

use axum::response::sse::Event;
use serde_json::{json, Value};
use std::{collections::BTreeSet, convert::Infallible};
use tokio::sync::mpsc::Sender;

use crate::{db, fix_worker::sse};

type Tx = Sender<Result<Event, Infallible>>;

/// Another run is going on. Nothing happened.
pub const BUSY: &str = "busy";
/// Something is missing, so the run did not start. Nothing happened.
pub const REFUSED: &str = "refused";
/// Issues were found, and a rule kept RepoReaper from working on them.
pub const HELD: &str = "held";
/// The issue that was asked for is closed or gone.
pub const STALE: &str = "stale";

/// Why RepoReaper left an issue alone although nothing went wrong.
const REFUSALS: [&str; 12] = [
    "repository_policy_blocked",
    "suite_policy_blocked",
    "suite_policy_unavailable",
    "pr_limit_reached",
    "existing_pr",
    "linked_pr_check_failed",
    "cancelled",
    "trust_gate_blocked",
    "trust_gate_unavailable",
    "pr_budget_denied",
    "pr_budget_unavailable",
    ISSUE_CLOSED,
];
pub const ISSUE_CLOSED: &str = "issue_closed";

/// Tell the stream that the run never started. `error` is for the page, `done` for everyone.
pub async fn refuse(tx: &Tx, status: &str, reason: &str) {
    let _ = tx.send(sse("error", json!({ "msg": reason }))).await;
    let end = json!({
        "status": status, "reason": reason, "retry": true,
        "total_fixed": 0, "total_attempted": 0, "cost": 0.0,
    });
    let _ = tx.send(sse("done", end)).await;
}

/// Close the stream of a run that did start. The ending is saved first, so that a reader that
/// lost the stream can still ask for it.
pub async fn end(tx: &Tx, run_id: &str, end: Value) {
    let _ = db::save(&format!("the end of run {run_id}"), || {
        db::get_conn()?.execute(
            "UPDATE repo_reaper_runs SET ending_json=?1 WHERE id=?2",
            [end.to_string().as_str(), run_id],
        )?;
        Ok(())
    })
    .await;
    let _ = tx.send(sse("done", end)).await;
}

/// Keep an issue out of the run, and say why. `retry` is whether later may be better.
pub fn hold(issue: &mut Value, reason: &str, retry: bool) {
    issue["status"] = json!("held");
    issue["eligibility_reason"] = json!(reason);
    issue["retry"] = json!(retry);
}

pub fn is_held(issue: &Value) -> bool {
    issue["status"] == "held"
}

/// Why no issue was left to work on: the status, the reason and whether later may be better.
pub fn nothing_to_fix(issues: &[Value]) -> (&'static str, String, bool) {
    if issues.is_empty() {
        let reason = "No open issue matched.".to_string();
        return (db::RunStatus::NoCandidates.as_str(), reason, false);
    }
    let reasons: BTreeSet<_> = issues
        .iter()
        .filter_map(|issue| issue["eligibility_reason"].as_str())
        .collect();
    let reason = reasons.into_iter().take(3).collect::<Vec<_>>().join(" ");
    let retry = issues.iter().any(|issue| issue["retry"] == true);
    let stale = issues.iter().all(|issue| issue["stale"] == true);
    (if stale { STALE } else { HELD }, reason, retry)
}

/// The attempts of a run that ended without a pull request.
pub struct Unfixed {
    /// One line for each attempt.
    pub reason: String,
    /// Rules stopped all of them, so nothing broke.
    pub refused: bool,
}

pub async fn unfixed(run_id: &str) -> anyhow::Result<Unfixed> {
    read_unfixed(&*db::wait_for_conn().await?, run_id)
}

pub fn read_unfixed(conn: &rusqlite::Connection, run_id: &str) -> anyhow::Result<Unfixed> {
    let mut attempts = conn.prepare(
        "SELECT repo, issue_number, COALESCE(skip_reason, status), COALESCE(error_msg, '')
         FROM repo_reaper_issue_attempts WHERE run_id=?1 AND status<>'fixed' ORDER BY rowid",
    )?;
    let attempts = attempts
        .query_map([run_id], |row| {
            let (repo, number): (String, i64) = (row.get(0)?, row.get(1)?);
            let (reason, detail): (String, String) = (row.get(2)?, row.get(3)?);
            let detail: String = detail.trim().chars().take(300).collect();
            let line = format!("{repo} #{number}: {reason}. {detail}");
            Ok((
                line.trim_end().to_string(),
                REFUSALS.contains(&reason.as_str()),
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let lines: Vec<_> = attempts.iter().map(|(line, _)| line.as_str()).collect();
    Ok(Unfixed {
        reason: lines.join("\n"),
        refused: !attempts.is_empty() && attempts.iter().all(|(_, refused)| *refused),
    })
}
