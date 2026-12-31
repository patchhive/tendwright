// outcomes.rs - What happened after a lesson matched a change

use axum::{
    extract::{Path, Query},
    http::StatusCode,
    Json,
};
use patchhive_product_core::repo_memory::{
    ChangeIdentity, ChangeResultRequest, GuardResultsRequest,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    db::{self, FailGuardOutcome, Observation, OutcomeCounts, OutcomeState},
    models::{FailGuardCandidate, FailGuardGuardrail},
};

use super::guardrail_scope::match_guardrail_scope;
use super::memory_run::truncate;
use super::{bad_request, checked_repo, internal_error, not_found, JsonResult};

const LIST_LIMIT: u32 = 200;

#[derive(Debug, Deserialize)]
pub struct OutcomeQuery {
    pub repo: Option<String>,
    pub guardrail_id: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct OutcomeListResponse {
    /// The most recently updated records, at most `limit`.
    pub outcomes: Vec<FailGuardOutcome>,
    /// Every record that fits the query, by state.
    pub counts: OutcomeCounts,
}

#[derive(Debug, Deserialize)]
pub struct OutcomeDecision {
    pub state: OutcomeState,
    #[serde(default)]
    pub note: String,
}

/// Notes which guardrails apply to a change. Requests without a change are advice for work
/// that has not produced one yet, or trials, and leave no record.
pub fn observe_change(
    repo: &str,
    consumer: &str,
    change: Option<&ChangeIdentity>,
    guardrails: &[FailGuardGuardrail],
    changed_paths: &[String],
    context_text: &str,
) -> rusqlite::Result<()> {
    let Some(change) = change.filter(|change| !change.change_ref.trim().is_empty()) else {
        return Ok(());
    };
    let observations = guardrails
        .iter()
        .filter(|guardrail| {
            let mut consumers = guardrail.suggestions.iter();
            consumers.any(|suggestion| suggestion.consumer == consumer)
        })
        .map(|guardrail| Observation {
            guardrail_id: guardrail.id.clone(),
            matched_paths: match_guardrail_scope(guardrail, consumer, changed_paths, context_text)
                .map(|scope| scope.paths),
        })
        .collect::<Vec<_>>();
    if observations.is_empty() {
        return Ok(());
    }
    let change = ChangeIdentity {
        change_ref: change.change_ref.trim().into(),
        revision: change.revision.trim().into(),
        title: truncate(change.title.trim(), 200),
    };
    db::observe_change(repo, &change, &observations)
}

/// Called for a failure that repeats one a lesson was made from. Only TrustGate names its
/// changes the same way in its reviews and its reports, so only its reports can show a miss.
pub fn note_repeat(report: &FailGuardCandidate, incident: &str) -> rusqlite::Result<()> {
    if incident.is_empty() || !report.source_type.starts_with("trustgate-") {
        return Ok(());
    }
    let Some(guardrail) = db::get_failguard_guardrail(&report.recurrence_of)? else {
        return Ok(());
    };
    // A match that was not recorded, because RepoMemory did not answer then, is no miss.
    let applies =
        match_guardrail_scope(&guardrail, "trust-gate", &report.affected_paths, "").is_some();
    if applies {
        return Ok(());
    }
    let change = ChangeIdentity {
        change_ref: incident.into(),
        revision: String::new(),
        title: report.title.clone(),
    };
    db::record_miss(&guardrail.id, &report.repo, &change)
}

pub async fn failguard_outcomes(
    Query(query): Query<OutcomeQuery>,
) -> JsonResult<OutcomeListResponse> {
    let repo = query
        .repo
        .as_deref()
        .filter(|repo| !repo.trim().is_empty())
        .map(checked_repo)
        .transpose()?;
    let guardrail_id = query.guardrail_id.as_deref().filter(|id| !id.is_empty());
    let limit = query.limit.unwrap_or(LIST_LIMIT).clamp(1, LIST_LIMIT);
    let outcomes = db::list_failguard_outcomes(repo.as_deref(), guardrail_id, limit)
        .map_err(internal_error)?;
    let mut counts = OutcomeCounts::new();
    for (guardrail, states) in
        db::count_failguard_outcomes(repo.as_deref()).map_err(internal_error)?
    {
        if guardrail_id.is_none_or(|wanted| wanted == guardrail) {
            for (state, count) in states {
                *counts.entry(state).or_default() += count;
            }
        }
    }
    Ok(Json(OutcomeListResponse { outcomes, counts }))
}

/// An operator says what happened. Service tokens cannot call this.
pub async fn decide_failguard_outcome(
    Path(id): Path<String>,
    Json(decision): Json<OutcomeDecision>,
) -> JsonResult<FailGuardOutcome> {
    if decision.state == OutcomeState::Missed {
        return Err(bad_request(
            "A miss is recorded from a reported failure. It cannot be chosen.",
        ));
    }
    let known = db::failguard_outcome(id.trim())
        .map_err(internal_error)?
        .ok_or_else(|| not_found("FailGuard outcome not found."))?;
    if known.state == OutcomeState::Missed {
        return Err((
            StatusCode::CONFLICT,
            Json(
                json!({ "error": "The lesson did not match this change, so there is no match to decide on." }),
            ),
        ));
    }
    let note = truncate(decision.note.trim(), 500);
    db::decide_outcome(&known.id, decision.state, &note)
        .map_err(internal_error)?
        .map(Json)
        .ok_or_else(|| not_found("FailGuard outcome not found."))
}

pub async fn report_change_result(Json(request): Json<ChangeResultRequest>) -> JsonResult<Value> {
    let repo = checked_repo(&request.repo)?;
    let change_ref = request.change_ref.trim();
    if change_ref.is_empty() {
        return Err(bad_request("Name the change whose result this is."));
    }
    let records = db::end_change(&repo, change_ref, request.result).map_err(internal_error)?;
    Ok(Json(json!({ "ok": true, "records": records })))
}

/// A service says what a commit did to the lessons' tests. It cannot name a state.
pub async fn report_guard_results(Json(request): Json<GuardResultsRequest>) -> JsonResult<Value> {
    let repo = checked_repo(&request.repo)?;
    let change = ChangeIdentity {
        change_ref: request.change.change_ref.trim().into(),
        revision: request.change.revision.trim().into(),
        title: String::new(),
    };
    if change.change_ref.is_empty() || change.revision.is_empty() {
        return Err(bad_request(
            "Name the change and the commit that was checked.",
        ));
    }
    let records = db::judge_change(&repo, &change, &request.results).map_err(internal_error)?;
    Ok(Json(json!({ "ok": true, "records": records })))
}
