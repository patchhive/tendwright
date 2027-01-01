//! One work item from its finding to its outcome: HiveCore's own records, and what the
//! receiving product kept about each try.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Serialize;
use serde_json::{json, Value};

use super::types::api_error;
use crate::{
    db::{self, WorkHistory},
    models::{ok, ApiEnvelope},
    state::AppState,
};

type ApiResult<T> = Result<Json<ApiEnvelope<T>>, (StatusCode, Json<ApiEnvelope<Value>>)>;

/// The newest runs that are asked about. Each one is a request to a product.
const ASKED_RUNS: usize = 10;

/// The parts of an attempt that a history needs. The patch itself stays with the product.
const ATTEMPT: [&str; 11] = [
    "id",
    "issue_number",
    "issue_title",
    "status",
    "skip_reason",
    "error_msg",
    "pr_url",
    "confidence",
    "cost_usd",
    "started_at",
    "finished_at",
];

#[derive(Debug, Serialize)]
pub struct WorkHistoryResponse {
    #[serde(flatten)]
    history: WorkHistory,
    runs: Vec<HistoryRun>,
    /// Earlier runs that were not asked about.
    runs_left_out: usize,
}

#[derive(Debug, Serialize)]
pub struct HistoryRun {
    product: String,
    run_id: String,
    /// Why the product's record could not be read. Empty when it was.
    problem: String,
    /// The tries at this work in that run, each with its decisions.
    attempts: Vec<Value>,
}

pub async fn work_item_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<WorkHistoryResponse> {
    let history = db::work_history(&id)
        .map_err(|error| {
            tracing::error!(work_item_id = %id, %error, "could not read the history of a work item");
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "work_ledger_unavailable",
                "HiveCore could not read the history of the work item.",
            )
        })?
        .ok_or_else(|| {
            api_error(
                StatusCode::NOT_FOUND,
                "work_item_not_found",
                "Work item was not found.",
            )
        })?;
    let all = history.runs();
    let runs_left_out = all.len().saturating_sub(ASKED_RUNS);
    let identity = &history.item.proposal.identity;
    let issue = identity.issue_number();
    let asked = all
        .into_iter()
        .skip(runs_left_out)
        .map(|(product, run_id)| {
            let state = state.clone();
            async move {
                let path = Path((product.clone(), run_id.clone()));
                let (problem, attempts) =
                    match super::overview::product_run_detail(State(state), path).await {
                        Ok(Json(answer)) => match answer.data {
                            Some(run) if run.detail_ok => {
                                let attempts = attempts(&run.detail, &identity.repository, issue);
                                (String::new(), attempts)
                            }
                            Some(run) => (run.error, Vec::new()),
                            None => ("The product gave no answer.".into(), Vec::new()),
                        },
                        Err((_, Json(answer))) => {
                            let reason = answer.error.map(|error| error.message);
                            (reason.unwrap_or_default(), Vec::new())
                        }
                    };
                HistoryRun {
                    product,
                    run_id,
                    problem,
                    attempts,
                }
            }
        });
    let runs = futures_util::future::join_all(asked).await;
    Ok(Json(ok(WorkHistoryResponse {
        history,
        runs,
        runs_left_out,
    })))
}

/// The attempts at this work. A run can work on more than one issue. Work on a repository as
/// a whole names no issue, and then every attempt there belongs to it.
fn attempts(run: &Value, repository: &str, issue: Option<u64>) -> Vec<Value> {
    let events = run["events"].as_array();
    let mine = |attempt: &&Value| {
        issue.is_none_or(|issue| attempt["issue_number"].as_u64() == Some(issue))
            && attempt["repo"]
                .as_str()
                .is_some_and(|repo| repo.eq_ignore_ascii_case(repository))
    };
    let attempts = run["attempts"].as_array().into_iter().flatten();
    attempts
        .filter(mine)
        .map(|attempt| {
            let decisions: Vec<Value> = events
                .into_iter()
                .flatten()
                .filter(|event| {
                    event["raw"]["attempt_id"].is_string()
                        && event["raw"]["attempt_id"] == attempt["id"]
                        && matches!(event["phase"].as_str(), Some("policy" | "failguard"))
                })
                .map(|event| {
                    json!({
                        "kind": event["artifact"]["kind"], "status": event["raw"]["status"],
                        "message": event["message"], "created_at": event["created_at"],
                        "metadata": event["artifact"]["metadata"],
                    })
                })
                .collect();
            let mut kept = json!({ "decisions": decisions });
            for field in ATTEMPT {
                kept[field] = attempt[field].clone();
            }
            kept
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_attempts_at_this_issue_belong_to_it() {
        let run = json!({
            "attempts": [
                {"id": "a", "repo": "Acme/Calc", "issue_number": 7, "status": "fixed", "cost_usd": 0.2, "patch_diff": "+long"},
                {"id": "b", "repo": "acme/calc", "issue_number": 8, "status": "error"},
                {"id": "c", "repo": "acme/web", "issue_number": 7, "status": "error"},
            ],
            "events": [
                {"raw": {"attempt_id": "a", "status": "succeeded"}, "phase": "policy", "message": "Safe.", "artifact": {"kind": "trust_gate.safe", "metadata": {"review_id": "r1"}}},
                {"raw": {"attempt_id": "a"}, "phase": "patch"},
                {"raw": {"attempt_id": "b"}, "phase": "policy"},
                {"raw": {"attempt_id": null}, "phase": "policy"},
            ],
        });
        let found = attempts(&run, "acme/calc", Some(7));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["status"], "fixed");
        let decisions = found[0]["decisions"].as_array().unwrap();
        assert_eq!(decisions.len(), 1);
        assert_eq!(decisions[0]["status"], "succeeded");
        assert_eq!(decisions[0]["metadata"]["review_id"], "r1");
        assert!(found[0].get("patch_diff").is_none());
        assert_eq!(attempts(&run, "acme/calc", None).len(), 2);
    }
}
