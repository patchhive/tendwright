// candidate_intake.rs - Decides what a reported failure means for the candidates already known

use std::sync::{Mutex, PoisonError};

use axum::{extract::State, Json};

use crate::{
    db,
    models::{
        FailGuardCandidate, FailGuardCandidateRequest, FailGuardCandidateResponse,
        FailGuardInterpretation,
    },
    state::AppState,
};

use super::failguard::{build_failguard_candidate, clean_failguard_items, normalize_source_type};
use super::{bad_request, internal_error, valid_repo, JsonResult};

/// What happened to a report.
enum Intake {
    Queued,
    Correlated,
    /// The same pull request, diff or run was reported before.
    AlreadyCounted,
    Dismissed,
    /// It is part of the failure that an existing lesson was made from.
    AlreadyPromoted,
}

/// Reviews arrive in parallel. Each report has to see what the one before it saved.
static INTAKE: Mutex<()> = Mutex::new(());

pub async fn create_failguard_candidate(
    State(state): State<AppState>,
    Json(mut request): Json<FailGuardCandidateRequest>,
) -> JsonResult<FailGuardCandidateResponse> {
    request.repo = request.repo.trim().to_string();
    request.title = request.title.trim().to_string();
    request.outcome = request.outcome.trim().to_string();
    request.lesson = request.lesson.trim().to_string();
    request.prevention = request.prevention.trim().to_string();
    request.source_type = normalize_source_type(&request.source_type);
    request.source_ref = request.source_ref.trim().to_string();

    if !valid_repo(&request.repo) {
        return Err(bad_request(
            "RepoMemory expects repos in owner/repo format.",
        ));
    }
    if request.title.is_empty() {
        return Err(bad_request("FailGuard candidates need a short title."));
    }
    if request.outcome.is_empty() {
        return Err(bad_request(
            "FailGuard candidates need the bad outcome they came from.",
        ));
    }

    let incident = match request.incident_ref.trim() {
        "" => request.source_ref.clone(),
        incident => incident.to_string(),
    };
    let (mut candidate, intake) =
        take_in(build_failguard_candidate(request), &incident).map_err(internal_error)?;

    // Asking the AI again costs money, so only new evidence is worth it.
    if candidate.status == "open"
        && !matches!(
            candidate.interpretation,
            FailGuardInterpretation::Observed { .. }
        )
    {
        candidate.interpretation =
            super::failguard_ai::interpret_candidate(&state.http, &candidate)
                .await
                .map_err(internal_error)?;
        db::save_failguard_interpretation(&candidate).map_err(internal_error)?;
    }

    let message = match intake {
        Intake::Queued => "FailGuard candidate queued for review.".into(),
        Intake::Correlated => format!(
            "FailGuard correlated this outcome with an open candidate now seen {} times.",
            candidate.occurrence_count
        ),
        Intake::AlreadyCounted => "FailGuard already counted this outcome.".into(),
        Intake::Dismissed => {
            "FailGuard recorded this outcome on a dismissed candidate, which stays dismissed."
                .into()
        }
        Intake::AlreadyPromoted => "FailGuard already made a lesson from this outcome.".to_string(),
    };
    Ok(Json(FailGuardCandidateResponse {
        ok: true,
        message,
        candidate,
    }))
}

fn take_in(
    mut incoming: FailGuardCandidate,
    incident: &str,
) -> rusqlite::Result<(FailGuardCandidate, Intake)> {
    let _one_at_a_time = INTAKE.lock().unwrap_or_else(PoisonError::into_inner);
    let known = db::related_failguard_candidates(&incoming.repo, &incoming.correlation_key)?;

    for candidate in known.iter().filter(|known| known.status == "promoted") {
        if db::failguard_incident_seen(&candidate.id, incident)? {
            return Ok((candidate.clone(), Intake::AlreadyPromoted));
        }
    }
    if let Some(guardrail_id) =
        db::find_promoted_failguard_guardrail(&incoming.repo, &incoming.correlation_key)?
    {
        incoming.recurrence_of = guardrail_id;
        incoming.resolution_note =
            "Possible recurrence of a previously promoted FailGuard lesson.".into();
    }

    // The newest decision counts. A failure that returns after a promotion needs a new
    // review, even if an operator once dismissed it.
    let existing = known
        .iter()
        .find(|known| known.status == "open")
        .or_else(|| known.first().filter(|known| known.status == "dismissed"));
    let Some(existing) = existing else {
        db::save_failguard_candidate(&incoming)?;
        db::record_failguard_incident(&incoming.id, incident)?;
        record_recurrence(&incoming)?;
        return Ok((incoming, Intake::Queued));
    };

    let new_incident = db::record_failguard_incident(&existing.id, incident)?;
    if new_incident {
        record_recurrence(&incoming)?;
    }
    let mut updated = existing.clone();
    updated.last_seen_at = incoming.last_seen_at.clone();
    if new_incident {
        updated.occurrence_count = updated.occurrence_count.saturating_add(1);
    }
    if existing.status == "dismissed" {
        db::update_failguard_candidate(&updated)?;
        return Ok((updated, Intake::Dismissed));
    }
    let paths = updated.affected_paths.clone();
    updated.affected_paths.extend(incoming.affected_paths);
    updated.affected_paths = clean_failguard_items(updated.affected_paths, 12);
    updated.updated_at = incoming.updated_at;
    if new_incident {
        updated.confidence = updated.confidence.max(incoming.confidence).min(96.0);
        if !incoming.source_ref.is_empty() {
            updated.source_ref = incoming.source_ref;
        }
        updated.evidence.extend(incoming.evidence);
        updated.evidence = clean_failguard_items(updated.evidence, 10);
        if updated.recurrence_of.is_empty() {
            updated.recurrence_of = incoming.recurrence_of;
        }
    }
    if new_incident || updated.affected_paths != paths {
        updated.interpretation = FailGuardInterpretation::pending();
    }
    db::update_failguard_candidate(&updated)?;
    let intake = if new_incident {
        Intake::Correlated
    } else {
        Intake::AlreadyCounted
    };
    Ok((updated, intake))
}

fn record_recurrence(incoming: &FailGuardCandidate) -> rusqlite::Result<()> {
    if incoming.recurrence_of.is_empty() {
        return Ok(());
    }
    db::record_failguard_recurrence(&incoming.recurrence_of, &incoming.last_seen_at)
}
