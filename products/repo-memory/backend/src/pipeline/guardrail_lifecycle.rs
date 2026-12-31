// guardrail_lifecycle.rs - Retires, restores and repairs FailGuard guardrails

use axum::{extract::Path, Json};

use crate::{
    db,
    models::{
        FailGuardCandidate, FailGuardGuardrail, FailGuardGuardrailResponse, FailGuardLessonRequest,
        MemoryEntry,
    },
};

use super::failguard::{
    candidate_correlation_key, compile_failguard_guardrail, save_failguard_lesson,
};
use super::{internal_error, not_found, JsonResult};

pub async fn retire_failguard_guardrail(
    Path(id): Path<String>,
) -> JsonResult<FailGuardGuardrailResponse> {
    let guardrail = find_guardrail(&id)?;
    set_memory_disposition(&guardrail, "suppressed", false)?;
    Ok(Json(FailGuardGuardrailResponse {
        ok: true,
        message: "FailGuard guardrail retired. It and its memory no longer apply to any change."
            .into(),
        guardrail: find_guardrail(&id)?,
    }))
}

pub async fn restore_failguard_guardrail(
    Path(id): Path<String>,
) -> JsonResult<FailGuardGuardrailResponse> {
    let guardrail = find_guardrail(&id)?;
    if guardrail.status != "active" {
        let blocks = guardrail.suggestions.iter().any(|suggestion| {
            suggestion.consumer == "trust-gate" && suggestion.severity == "block"
        });
        set_memory_disposition(&guardrail, if blocks { "policy" } else { "signal" }, blocks)?;
    }
    Ok(Json(FailGuardGuardrailResponse {
        ok: true,
        message: "FailGuard guardrail is active.".into(),
        guardrail: find_guardrail(&id)?,
    }))
}

fn find_guardrail(id: &str) -> Result<FailGuardGuardrail, super::JsonError> {
    db::get_failguard_guardrail(id.trim())
        .map_err(internal_error)?
        .ok_or_else(|| not_found("FailGuard guardrail not found."))
}

fn set_memory_disposition(
    guardrail: &FailGuardGuardrail,
    disposition: &str,
    pinned: bool,
) -> Result<(), super::JsonError> {
    db::save_memory_curation(&guardrail.repo, &guardrail.memory_ref, disposition, pinned)
        .map_err(internal_error)
}

/// Runs at every start. Gives a promoted candidate a guardrail when it has none, and
/// never changes a guardrail that a candidate already has.
pub fn backfill_promoted_guardrails() -> anyhow::Result<u32> {
    db::repair_failguard_guardrails()?;
    let mut candidates = db::list_failguard_candidates(None, Some("all"))?;
    for candidate in &mut candidates {
        fill_missing_candidate_fields(candidate)?;
    }
    let mut created = 0;
    for candidate in candidates.iter().filter(|candidate| {
        candidate.status == "promoted" && !candidate.memory_ref.trim().is_empty()
    }) {
        let guardrails = db::list_failguard_guardrails(None, Some("all"))?;
        if guardrails
            .iter()
            .any(|guardrail| guardrail.candidate_id == candidate.id)
        {
            continue;
        }
        let entry = MemoryEntry {
            memory_ref: candidate.memory_ref.clone(),
            repo: candidate.repo.clone(),
            disposition: "policy".into(),
            pinned: true,
            ..MemoryEntry::default()
        };
        let guardrail = compile_failguard_guardrail(&lesson_from(candidate), &entry, &candidate.id);
        if guardrails
            .iter()
            .any(|existing| existing.id == guardrail.id)
        {
            if let Err((_, body)) = restore_replaced_guardrail(candidate, &guardrails) {
                tracing::warn!(candidate = %candidate.id, error = %body.0, "could not restore a replaced FailGuard guardrail");
                continue;
            }
        } else {
            db::save_failguard_guardrail(&guardrail)?;
        }
        created += 1;
    }
    // A guardrail created above may belong to a memory that was already suppressed.
    db::repair_failguard_guardrails()?;
    Ok(created)
}

/// Another lesson took this candidate's row. Its own copy comes back from the candidate,
/// because the text the operator typed at promotion was lost with the row. It comes back
/// retired when it would cover every change or its memory was suppressed.
fn restore_replaced_guardrail(
    candidate: &FailGuardCandidate,
    guardrails: &[FailGuardGuardrail],
) -> Result<(), super::JsonError> {
    let old_ref = &candidate.memory_ref;
    let mut lesson = lesson_from(candidate);
    if lesson.affected_paths.is_empty()
        || db::memory_is_suppressed(&candidate.repo, old_ref).map_err(internal_error)?
    {
        lesson.disposition = "suppressed".into();
        lesson.whole_repo = true;
    }
    let response = save_failguard_lesson(lesson, &candidate.id)?;
    let old_memory_in_use = guardrails
        .iter()
        .any(|guardrail| guardrail.repo == candidate.repo && guardrail.memory_ref == *old_ref);
    if !old_memory_in_use {
        db::save_memory_curation(&candidate.repo, old_ref, "suppressed", false)
            .map_err(internal_error)?;
    }
    db::update_failguard_candidate_status(
        &candidate.id,
        "promoted",
        Some(&response.entry.memory_ref),
        "Guardrail restored after another lesson had replaced it. Check its text and paths.",
    )
    .map_err(internal_error)?;
    Ok(())
}

fn lesson_from(candidate: &FailGuardCandidate) -> FailGuardLessonRequest {
    FailGuardLessonRequest {
        repo: candidate.repo.clone(),
        title: candidate.title.clone(),
        outcome: candidate.outcome.clone(),
        lesson: candidate.lesson.clone(),
        prevention: candidate.prevention.clone(),
        affected_paths: candidate.affected_paths.clone(),
        evidence: candidate.evidence.clone(),
        disposition: "policy".into(),
        pinned: true,
        whole_repo: false,
        guard: None,
    }
}

fn fill_missing_candidate_fields(candidate: &mut FailGuardCandidate) -> anyhow::Result<()> {
    let mut changed = false;
    if candidate.correlation_key.trim().is_empty() {
        candidate.correlation_key = candidate_correlation_key(
            &candidate.repo,
            &candidate.source_type,
            &candidate.title,
            &candidate.affected_paths,
        );
        changed = true;
    }
    if candidate.last_seen_at.trim().is_empty() {
        candidate.last_seen_at = if candidate.updated_at.trim().is_empty() {
            candidate.created_at.clone()
        } else {
            candidate.updated_at.clone()
        };
        changed = true;
    }
    if changed {
        db::update_failguard_candidate(candidate)?;
    }
    Ok(())
}
