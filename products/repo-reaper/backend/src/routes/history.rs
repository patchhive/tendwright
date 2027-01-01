use crate::db::get_conn;
use crate::github::{gh_check_rate_limit, gh_delete_branch, gh_poll_pr};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use patchhive_product_core::{
    contract,
    history::{flagged, json_column, read_one, read_rows, HistoryResult, Rows},
};
use rusqlite::{types::ValueRef, Connection, OptionalExtension, Row};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/history", get(get_history))
        .route("/history/{run_id}", get(get_run))
        .route("/runs", get(get_runs_contract))
        .route("/runs/{run_id}", get(get_run))
        .route("/runs/by-operation/{operation_id}", get(get_operation))
        .route("/runs/{run_id}/events", get(get_run_events))
        .route("/runs/{run_id}/artifacts", get(get_run_artifacts))
        .route("/diff/{run_id}/{issue_number}", get(get_diff))
        .route("/leaderboard", get(get_leaderboard))
        .route("/rejected", get(get_rejected))
        .route("/pr-tracking", get(get_tracked_prs))
        .route("/pr-tracking/refresh", post(refresh_pr_body))
        .route("/pr-tracking/{repo}/{pr_number}/refresh", post(refresh_pr))
        .route("/github/rate-limit", get(rate_limit_check))
}

/// What became of a run, for the caller that started it and lost the stream.
/// `ending` is the stream's final event, or null while the run goes on or is being looked into.
async fn get_operation(Path(operation_id): Path<String>) -> (StatusCode, Json<Value>) {
    let found = crate::db::wait_for_conn().await.and_then(|conn| {
        let found = conn.query_row(
            "SELECT id, ending_json FROM repo_reaper_runs WHERE operation_id=?1",
            [&operation_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        );
        Ok(found.optional()?)
    });
    match found {
        Ok(Some((run_id, ending))) => {
            let ending = ending.and_then(|text| serde_json::from_str::<Value>(&text).ok());
            (
                StatusCode::OK,
                Json(json!({ "run_id": run_id, "ending": ending })),
            )
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": contract::UNKNOWN_OPERATION })),
        ),
        Err(error) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": format!("RepoReaper could not read its runs: {error:#}") })),
        ),
    }
}

fn run_target_repo(config_json: &str) -> Option<String> {
    let value: Value = serde_json::from_str(config_json).ok()?;
    // A follow-up, and a webhook run of an earlier version, name their repository differently.
    ["target_repo", "repo"]
        .iter()
        .find_map(|key| value[*key].as_str())
        .map(str::trim)
        .filter(|target| !target.is_empty())
        .map(ToOwned::to_owned)
}

fn load_run_events(
    conn: &Connection,
    run_id: &str,
) -> HistoryResult<Rows<contract::ProductRunEvent>> {
    read_rows(
        conn,
        "SELECT sequence,attempt_id,phase,kind,status,message,metadata_json,created_at
         FROM repo_reaper_run_artifacts WHERE run_id=?1 ORDER BY sequence",
        [run_id],
        |row| {
            let metadata: Value = match row.get_ref(6)? {
                ValueRef::Null => json!({}),
                _ => json_column(row, 6)?,
            };
            let sequence = row.get::<_, i64>(0)?.max(0) as u64;
            let attempt_id = row.get::<_, Option<String>>(1)?;
            let phase = row.get::<_, String>(2)?;
            let kind = row.get::<_, String>(3)?;
            let status = row.get::<_, String>(4)?;
            let message = row.get::<_, String>(5)?;
            let created_at = row.get::<_, String>(7)?;
            let level = match status.as_str() {
                "failed" | "error" => contract::RunEventLevel::Error,
                "rejected" | "skipped" | "not-verified" | "partial" => {
                    contract::RunEventLevel::Warn
                }
                "succeeded" | "success" | "passed" | "fixed" | "done" => {
                    contract::RunEventLevel::Success
                }
                _ => contract::RunEventLevel::Info,
            };
            let artifact = contract::ProductRunArtifact::new(&kind, &message).metadata(metadata);
            Ok(contract::ProductRunEvent::new(
                format!("evt_{run_id}_{sequence}"),
                run_id,
                phase,
                level,
                message,
                created_at,
            )
            .product_slug("repo-reaper")
            .sequence(sequence)
            .source(kind)
            .actor("RepoReaper")
            .artifact(artifact)
            .raw(json!({"attempt_id": attempt_id, "status": status})))
        },
    )
}

async fn get_run_events(Path(run_id): Path<String>) -> HistoryResult<Response> {
    let conn = crate::db::wait_for_conn().await?;
    let events = load_run_events(&conn, &run_id)?;
    Ok(flagged(
        events.unreadable,
        contract::run_events_response("repo-reaper", &run_id, events.items),
    ))
}

async fn get_run_artifacts(run_id: Path<String>) -> HistoryResult<Response> {
    get_run_events(run_id).await
}

const RUN_COLUMNS: &str = "id, started_at, finished_at, total_fixed, total_attempted, \
     total_cost_usd, status, config_json, dry_run";

fn run_row(r: &Row<'_>) -> anyhow::Result<Value> {
    let config_json = r.get::<_, Option<String>>(7)?.unwrap_or_default();
    let target_repo = run_target_repo(&config_json);
    let run_style = if target_repo.is_some() {
        "targeted"
    } else {
        "autonomous"
    };
    Ok(json!({
        "id": r.get::<_, String>(0)?,
        "started_at": r.get::<_, String>(1)?,
        "finished_at": r.get::<_, Option<String>>(2)?,
        "total_fixed": r.get::<_, i64>(3)?,
        "total_attempted": r.get::<_, i64>(4)?,
        "total_cost_usd": r.get::<_, f64>(5)?,
        "status": r.get::<_, String>(6)?,
        "target_repo": target_repo,
        "run_style": run_style,
        "dry_run": r.get::<_, i64>(8)? != 0,
        "settings": crate::pipeline::run_settings(&config_json),
    }))
}

fn load_runs(conn: &Connection) -> HistoryResult<Rows<Value>> {
    let sql = format!("SELECT {RUN_COLUMNS} FROM repo_reaper_runs ORDER BY started_at DESC");
    read_rows(conn, &sql, [], run_row)
}

const ATTEMPT_COLUMNS: &str = "run_id, id, repo, issue_number, issue_title, issue_url, status, \
     skip_reason, pr_url, pr_number, reaper_agent, smith_agent, gatekeeper_agent, started_at, \
     finished_at, duration_seconds, cost_usd, patch_diff, error_msg, confidence";

/// An attempt, with the run it belongs to.
fn attempt_row(r: &Row<'_>) -> anyhow::Result<(String, Value)> {
    let attempt = json!({
        "id": r.get::<_, String>(1)?,
        "repo": r.get::<_, String>(2)?,
        "issue_number": r.get::<_, i64>(3)?,
        "issue_title": r.get::<_, String>(4)?,
        "issue_url": r.get::<_, Option<String>>(5)?,
        "status": r.get::<_, String>(6)?,
        "skip_reason": r.get::<_, Option<String>>(7)?,
        "pr_url": r.get::<_, Option<String>>(8)?,
        "pr_number": r.get::<_, Option<i64>>(9)?,
        "reaper_agent": r.get::<_, String>(10)?,
        "smith_agent": r.get::<_, Option<String>>(11)?,
        "gatekeeper_agent": r.get::<_, String>(12)?,
        "started_at": r.get::<_, String>(13)?,
        "finished_at": r.get::<_, Option<String>>(14)?,
        "duration_seconds": r.get::<_, Option<f64>>(15)?,
        "cost_usd": r.get::<_, f64>(16)?,
        "patch_diff": r.get::<_, Option<String>>(17)?,
        "error_msg": r.get::<_, Option<String>>(18)?,
        "confidence": r.get::<_, i32>(19)?,
    });
    Ok((r.get(0)?, attempt))
}

async fn get_runs_contract() -> HistoryResult<Json<contract::ProductRunsResponse>> {
    let runs = load_runs(&*crate::db::wait_for_conn().await?)?;
    Ok(Json(contract::runs_from_history("repo-reaper", runs)))
}

async fn get_history() -> HistoryResult<Response> {
    let conn = crate::db::wait_for_conn().await?;
    let mut runs = load_runs(&conn)?;
    let sql = format!(
        "SELECT {ATTEMPT_COLUMNS} FROM repo_reaper_issue_attempts ORDER BY run_id, started_at"
    );
    let attempts = read_rows(&conn, &sql, [], attempt_row)?;

    let mut attempts_by_run: HashMap<String, Vec<Value>> = HashMap::new();
    for (run_id, attempt) in attempts.items {
        attempts_by_run.entry(run_id).or_default().push(attempt);
    }
    for run in &mut runs.items {
        let run_id = run["id"].as_str().unwrap_or_default();
        run["attempts"] = json!(attempts_by_run.remove(run_id).unwrap_or_default());
    }
    Ok(flagged(
        runs.unreadable + attempts.unreadable,
        json!({ "history": runs.items }),
    ))
}

async fn get_run(Path(run_id): Path<String>) -> HistoryResult<Response> {
    let conn = crate::db::wait_for_conn().await?;
    let sql = format!("SELECT {RUN_COLUMNS} FROM repo_reaper_runs WHERE id=?1");
    let Some(mut run) = read_one(&conn, &sql, [&run_id], run_row)? else {
        let body = Json(json!({ "error": "not found" }));
        return Ok((StatusCode::NOT_FOUND, body).into_response());
    };
    let sql = format!(
        "SELECT {ATTEMPT_COLUMNS} FROM repo_reaper_issue_attempts WHERE run_id=?1 \
         ORDER BY started_at"
    );
    let attempts = read_rows(&conn, &sql, [&run_id], |row| Ok(attempt_row(row)?.1))?;
    let events = load_run_events(&conn, &run_id)?;
    let dry_stalk = read_one(
        &conn,
        "SELECT repos_json, issues_json, report_json, scoring_available, analysis_available
         FROM repo_reaper_dry_stalk_runs WHERE run_id=?1",
        [&run_id],
        |row| {
            let report: Value = match row.get_ref(2)? {
                ValueRef::Null => Value::Null,
                _ => json_column(row, 2)?,
            };
            Ok(json!({
                "repos": json_column::<Value>(row, 0)?,
                "issues": json_column::<Value>(row, 1)?,
                "report": report,
                "scoring_available": row.get::<_, i64>(3)? != 0,
                "analysis_available": row.get::<_, i64>(4)? != 0,
            }))
        },
    )?;
    run["attempts"] = json!(attempts.items);
    run["events"] = json!(events.items);
    if let Some(dry_stalk) = dry_stalk {
        run["dry_stalk"] = dry_stalk;
    }
    Ok(flagged(attempts.unreadable + events.unreadable, run))
}

async fn get_diff(Path((run_id, issue_number)): Path<(String, i64)>) -> HistoryResult<Json<Value>> {
    let conn = crate::db::wait_for_conn().await?;
    let diff = read_one(
        &conn,
        "SELECT patch_diff FROM repo_reaper_issue_attempts WHERE run_id=?1 AND issue_number=?2",
        rusqlite::params![run_id, issue_number],
        |row| Ok(row.get::<_, Option<String>>(0)?),
    )?;
    Ok(Json(json!({ "diff": diff.flatten() })))
}

/// The rows of a query under one name.
async fn answer(
    name: &str,
    sql: &str,
    decode: impl FnMut(&Row<'_>) -> anyhow::Result<Value>,
) -> HistoryResult<Response> {
    let conn = crate::db::wait_for_conn().await?;
    let rows = read_rows(&conn, sql, [], decode)?;
    Ok(flagged(rows.unreadable, json!({ name: rows.items })))
}

async fn get_leaderboard() -> HistoryResult<Response> {
    let sql = "SELECT agent_name, provider, model, role, total_fixed, total_skipped, total_errors,
         total_cost_usd,
         CASE WHEN (total_fixed+total_skipped+total_errors)>0
              THEN ROUND(100.0*total_fixed/(total_fixed+total_skipped+total_errors),1)
              ELSE 0.0 END AS fix_rate
         FROM repo_reaper_agent_performance ORDER BY fix_rate DESC, total_fixed DESC";
    answer("leaderboard", sql, |r| {
        Ok(json!({
            "agent_name": r.get::<_, String>(0)?,
            "provider": r.get::<_, String>(1)?,
            "model": r.get::<_, String>(2)?,
            "role": r.get::<_, String>(3)?,
            "total_fixed": r.get::<_, i64>(4)?,
            "total_skipped": r.get::<_, i64>(5)?,
            "total_errors": r.get::<_, i64>(6)?,
            "total_cost_usd": r.get::<_, f64>(7)?,
            "fix_rate": r.get::<_, f64>(8)?,
        }))
    })
    .await
}

async fn get_rejected() -> HistoryResult<Response> {
    let sql = "SELECT id, run_id, repo, issue_number, issue_title, reason, smith_feedback,
         confidence, created_at FROM repo_reaper_rejected_patches ORDER BY created_at DESC";
    answer("rejected", sql, |r| {
        Ok(json!({
            "id": r.get::<_, String>(0)?,
            "run_id": r.get::<_, String>(1)?,
            "repo": r.get::<_, String>(2)?,
            "issue_number": r.get::<_, i64>(3)?,
            "issue_title": r.get::<_, String>(4)?,
            "reason": r.get::<_, String>(5)?,
            "smith_feedback": r.get::<_, String>(6)?,
            "confidence": r.get::<_, i32>(7)?,
            "created_at": r.get::<_, String>(8)?,
        }))
    })
    .await
}

async fn get_tracked_prs() -> HistoryResult<Response> {
    let sql = "SELECT pr_number, repo, run_id, opened_at, last_checked, state, merged,
         review_state FROM repo_reaper_pr_tracking ORDER BY opened_at DESC";
    answer("prs", sql, |r| {
        Ok(json!({
            "pr_number": r.get::<_, i64>(0)?,
            "repo": r.get::<_, String>(1)?,
            "run_id": r.get::<_, String>(2)?,
            "opened_at": r.get::<_, String>(3)?,
            "last_checked": r.get::<_, Option<String>>(4)?,
            "state": r.get::<_, String>(5)?,
            "merged": r.get::<_, i32>(6)?,
            "review_state": r.get::<_, Option<String>>(7)?,
        }))
    })
    .await
}

async fn refresh_pr(
    Path((repo, pr_number)): Path<(String, i64)>,
    State(state): State<AppState>,
) -> Json<Value> {
    let pr_state = gh_poll_pr(&state.http, &repo, pr_number, None).await;
    if pr_state["state"] == "unknown" {
        return Json(pr_state);
    }
    let merged = pr_state["merged"].as_bool().unwrap_or(false);
    if merged && patchhive_product_core::emergency_stop::refusal().is_some() {
        return Json(pr_state); // Its branch is deleted once the stop is over.
    }
    let issue_number: Option<i64> = if let Ok(conn) = get_conn() {
        let issue_number = conn
            .query_row(
                "SELECT issue_number FROM repo_reaper_issue_attempts WHERE run_id IN (
                 SELECT run_id FROM repo_reaper_pr_tracking WHERE pr_number=?1 AND repo=?2
             ) AND pr_number=?1 LIMIT 1",
                rusqlite::params![pr_number, repo],
                |r| r.get(0),
            )
            .ok();
        let _ = conn.execute(
            "UPDATE repo_reaper_pr_tracking SET state=?1,merged=?2,review_state=?3,last_checked=?4 WHERE pr_number=?5 AND repo=?6",
            rusqlite::params![
                pr_state["state"].as_str().unwrap_or("open"), merged as i32,
                pr_state["review_state"].as_str(), chrono::Utc::now().to_rfc3339(),
                pr_number, repo,
            ],
        );
        issue_number
    } else {
        return Json(pr_state);
    };
    if merged {
        let branch_issue = issue_number.unwrap_or(pr_number);
        gh_delete_branch(
            &state.http,
            &repo,
            &format!("reaper/issue-{branch_issue}"),
            None,
            None,
        )
        .await;
    }
    Json(pr_state)
}

#[derive(Deserialize)]
struct RefreshPrRequest {
    repo: String,
    pr_number: i64,
}

async fn refresh_pr_body(
    State(state): State<AppState>,
    Json(body): Json<RefreshPrRequest>,
) -> Json<Value> {
    refresh_pr(Path((body.repo, body.pr_number)), State(state)).await
}

async fn rate_limit_check(State(state): State<AppState>) -> Json<Value> {
    Json(gh_check_rate_limit(&state.http, None).await)
}
