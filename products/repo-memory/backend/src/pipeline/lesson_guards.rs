// lesson_guards.rs - The regression test that guards a lesson

use axum::{
    extract::{Path, State},
    Json,
};
use patchhive_github_data::{decode_content, fetch_content_file, fetch_repository};
use patchhive_product_core::lesson_guard::LessonGuard;
use serde::Deserialize;

use crate::{db, models::FailGuardGuardrailResponse, state::AppState};

use super::{bad_request, internal_error, not_found, JsonError, JsonResult};

#[derive(Debug, Deserialize)]
pub struct GuardRequest {
    /// `None` takes the guard away.
    pub guard: Option<LessonGuard>,
}

/// A guard that can be saved, and what to tell the operator about it.
#[derive(Debug)]
pub struct CheckedGuard {
    pub guard: Option<LessonGuard>,
    pub note: &'static str,
}

/// Refuses a guard that is not in the repository. It would report every later change to its
/// file. A file that cannot be read does not stop the lesson.
pub async fn check_guard(
    state: &AppState,
    repo: &str,
    guard: Option<&LessonGuard>,
) -> Result<CheckedGuard, JsonError> {
    let Some(guard) = guard else {
        return Ok(CheckedGuard {
            guard: None,
            note: "",
        });
    };
    let guard = guard.checked().map_err(bad_request)?;
    let note = match read_from_default_branch(state, repo, &guard.path).await {
        Some(file) if guard.is_in(&file) => " Its test was found on the default branch.",
        Some(_) => {
            return Err(bad_request(
                "The test is not in that file on the default branch. Paste it as it stands there, and merge the fix first.",
            ))
        }
        None => " Its test could not be looked up on GitHub, so check the path and the text.",
    };
    Ok(CheckedGuard {
        guard: Some(guard),
        note,
    })
}

async fn read_from_default_branch(state: &AppState, repo: &str, path: &str) -> Option<String> {
    let branch = fetch_repository(&state.http, repo)
        .await
        .ok()?
        .default_branch;
    let file = fetch_content_file(&state.http, repo, path, &branch).await;
    decode_content(&file.ok()?)
}

/// Gives a saved lesson a guard, changes it or takes it away. Service tokens cannot call
/// this, because a wrong guard lets changes through.
pub async fn set_guardrail_guard(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<GuardRequest>,
) -> JsonResult<FailGuardGuardrailResponse> {
    let find = || {
        db::get_failguard_guardrail(id.trim())
            .map_err(internal_error)?
            .ok_or_else(|| not_found("FailGuard guardrail not found."))
    };
    let guardrail = find()?;
    let checked = check_guard(&state, &guardrail.repo, request.guard.as_ref()).await?;
    db::set_guard(&guardrail.id, checked.guard.as_ref()).map_err(internal_error)?;
    let message = match &checked.guard {
        Some(_) => format!("The lesson is guarded by its test.{}", checked.note),
        None => "The lesson has no test. It applies to every change of its files again.".into(),
    };
    Ok(Json(FailGuardGuardrailResponse {
        ok: true,
        message,
        guardrail: find()?,
    }))
}
