// simulation.rs - Tries a lesson on the changes TrustGate reviewed, before it is promoted

use std::collections::HashSet;

use axum::{extract::State, Json};
use patchhive_product_core::lesson_guard::{GuardState, LessonGuard};
use patchhive_product_core::trust_gate::{fetch_reviewed_changes, ReviewedChange, ReviewedChanges};
use serde::{Deserialize, Serialize};

use crate::{
    db,
    models::{FailGuardGuardrail, FailGuardLessonRequest, MemoryEntry},
    state::AppState,
};

use super::failguard::{clean_failguard_items, compile_failguard_guardrail};
use super::guardrail_scope::match_guardrail_scope;
use super::{bad_request, checked_repo, internal_error, normalize_disposition, JsonResult};

const CONSUMER: &str = "trust-gate";

#[derive(Debug, Deserialize)]
pub struct SimulationRequest {
    pub repo: String,
    /// The candidate under review. Empty for a lesson that is captured directly.
    #[serde(default)]
    pub candidate_id: String,
    #[serde(default)]
    pub affected_paths: Vec<String>,
    pub disposition: String,
    pub pinned: bool,
    #[serde(default)]
    pub guard: Option<LessonGuard>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Simulation {
    Replayed(Replay),
    /// TrustGate has no reviews for this repository. That says nothing about the lesson.
    NothingToReplay {
        unreadable: u32,
    },
    TrustGateNotConnected,
    Failed {
        message: String,
    },
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Replay {
    pub severity: String,
    pub changes: usize,
    pub oldest: String,
    pub newest: String,
    pub older_left_out: bool,
    pub unreadable: u32,
    /// Changes the lesson applies to, the ones that would lose `safe` first.
    pub affected: Vec<AffectedChange>,
    pub safe_changes: usize,
    pub safe_affected: usize,
    /// Whether the lesson has a test. The numbers below stay 0 without one.
    pub guarded: bool,
    /// Changes in the lesson's scope that kept its test. The lesson lets them through.
    pub guard_kept: usize,
    /// Changes to the test's file whose saved diff does not show whether the test changed.
    pub unsure: usize,
    /// Changes that reported this failure, and how many of them the lesson catches.
    pub reported: usize,
    pub reported_caught: usize,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct AffectedChange {
    pub title: String,
    pub url: String,
    pub review_id: String,
    pub reviewed_at: String,
    pub before: String,
    /// Empty when the saved diff cannot tell.
    pub after: String,
    pub matched_paths: Vec<String>,
    pub reported: bool,
}

pub async fn simulate_failguard_lesson(
    State(state): State<AppState>,
    Json(request): Json<SimulationRequest>,
) -> JsonResult<Simulation> {
    let repo = checked_repo(&request.repo)?;
    let guard = request
        .guard
        .as_ref()
        .map(LessonGuard::checked)
        .transpose()
        .map_err(bad_request)?;
    let guardrail = proposed_guardrail(&repo, &request, guard);
    if guardrail.status != "active" {
        return Err(bad_request(
            "A suppressed lesson applies to no change, so there is nothing to simulate.",
        ));
    }
    let incidents = db::failguard_incidents(request.candidate_id.trim()).map_err(internal_error)?;
    let simulation =
        match fetch_reviewed_changes(&state.http, &repo, guardrail.guard.as_ref()).await {
            Ok(Some(reviewed)) => replay(&guardrail, &reviewed, &incidents),
            Ok(None) => Simulation::TrustGateNotConnected,
            Err(error) => Simulation::Failed {
                message: format!("The saved reviews could not be read: {error}."),
            },
        };
    Ok(Json(simulation))
}

/// Compiled by the same code as a real promotion, so both cover the same files.
fn proposed_guardrail(
    repo: &str,
    request: &SimulationRequest,
    guard: Option<LessonGuard>,
) -> FailGuardGuardrail {
    let disposition = normalize_disposition(&request.disposition).to_string();
    let entry = MemoryEntry {
        repo: repo.into(),
        disposition: disposition.clone(),
        pinned: request.pinned,
        ..MemoryEntry::default()
    };
    let lesson = FailGuardLessonRequest {
        repo: repo.into(),
        title: String::new(),
        outcome: String::new(),
        lesson: String::new(),
        prevention: String::new(),
        affected_paths: clean_failguard_items(request.affected_paths.clone(), 12),
        evidence: Vec::new(),
        disposition,
        pinned: request.pinned,
        whole_repo: true,
        guard,
    };
    compile_failguard_guardrail(&lesson, &entry, "")
}

fn replay(
    guardrail: &FailGuardGuardrail,
    reviewed: &ReviewedChanges,
    incidents: &HashSet<String>,
) -> Simulation {
    let changes = &reviewed.changes;
    let (Some(newest), Some(oldest)) = (changes.first(), changes.last()) else {
        return Simulation::NothingToReplay {
            unreadable: reviewed.unreadable,
        };
    };
    let severity = guardrail
        .suggestions
        .iter()
        .find(|suggestion| suggestion.consumer == CONSUMER)
        .map(|suggestion| suggestion.severity.clone())
        .unwrap_or_default();
    let applies = |paths: &[String]| match_guardrail_scope(guardrail, CONSUMER, paths, "");
    let is_reported = |change: &ReviewedChange| incidents.contains(&change.incident_ref);

    let guarded = guardrail.guard.is_some();
    let guard_kept = changes
        .iter()
        .filter(|change| change.guard_state == Some(GuardState::Kept))
        .filter(|change| guarded && applies(&change.paths).is_some())
        .count();
    let mut affected = changes
        .iter()
        .filter(|change| !guarded || change.guard_state != Some(GuardState::Kept))
        .filter_map(|change| {
            applies(&change.paths).map(|scope| AffectedChange {
                title: change.title.clone(),
                url: change.url.clone(),
                review_id: change.review_id.clone(),
                reviewed_at: change.reviewed_at.clone(),
                before: change.recommendation.clone(),
                after: after(change, &severity, guarded),
                matched_paths: scope.paths,
                reported: is_reported(change),
            })
        })
        .collect::<Vec<_>>();
    // Stable, so each group stays newest first.
    affected.sort_by_key(|change| change.before != "safe");

    let reported = changes.iter().filter(|change| is_reported(change));
    Simulation::Replayed(Replay {
        changes: changes.len(),
        oldest: oldest.reviewed_at.clone(),
        newest: newest.reviewed_at.clone(),
        older_left_out: reviewed.older_left_out,
        unreadable: reviewed.unreadable,
        safe_changes: count_safe(changes.iter().map(|change| &change.recommendation)),
        safe_affected: count_safe(
            affected
                .iter()
                .filter(|change| !change.after.is_empty())
                .map(|change| &change.before),
        ),
        guarded,
        guard_kept,
        unsure: affected
            .iter()
            .filter(|change| change.after.is_empty())
            .count(),
        reported: reported.clone().count(),
        // A later push may have dropped the file that failed.
        reported_caught: reported
            .filter(|change| {
                if guarded {
                    // Only what the saved diff proves.
                    return applies(&change.paths).is_some()
                        && matches!(
                            change.guard_state,
                            Some(GuardState::Removed | GuardState::Changed)
                        );
                }
                applies(&change.paths).is_some()
                    || (!change.earlier_paths.is_empty()
                        && applies(&change.earlier_paths).is_some())
            })
            .count(),
        severity,
        affected,
    })
}

fn count_safe<'a>(verdicts: impl Iterator<Item = &'a String>) -> usize {
    verdicts.filter(|verdict| *verdict == "safe").count()
}

/// A verdict that is `block` already cannot get worse, whatever happened to the test.
fn after(change: &ReviewedChange, severity: &str, guarded: bool) -> String {
    match change.guard_state {
        Some(GuardState::Removed) => stricter(&change.recommendation, severity),
        Some(GuardState::Changed) => stricter(&change.recommendation, "warn"),
        _ if guarded && change.recommendation != "block" => String::new(),
        _ => stricter(&change.recommendation, severity),
    }
}

fn stricter(before: &str, severity: &str) -> String {
    if before == "block" || severity == "block" {
        "block"
    } else {
        "warn"
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(name: &str, verdict: &str, paths: &[&str], earlier: &[&str]) -> ReviewedChange {
        let owned = |paths: &[&str]| paths.iter().map(|path| path.to_string()).collect();
        ReviewedChange {
            incident_ref: name.into(),
            title: name.into(),
            recommendation: verdict.into(),
            reviewed_at: format!("time of {name}"),
            paths: owned(paths),
            earlier_paths: owned(earlier),
            ..ReviewedChange::default()
        }
    }

    fn try_on(paths: &[&str], disposition: &str, changes: Vec<ReviewedChange>) -> Simulation {
        try_guarded(paths, disposition, changes, None)
    }

    fn try_guarded(
        paths: &[&str],
        disposition: &str,
        changes: Vec<ReviewedChange>,
        guard: Option<LessonGuard>,
    ) -> Simulation {
        let request = SimulationRequest {
            repo: "acme/app".into(),
            candidate_id: String::new(),
            affected_paths: paths.iter().map(|path| path.to_string()).collect(),
            disposition: disposition.into(),
            pinned: disposition == "policy",
            guard: None,
        };
        let reviewed = ReviewedChanges {
            changes,
            ..ReviewedChanges::default()
        };
        let incidents = HashSet::from(["failed".to_string(), "never reviewed".to_string()]);
        replay(
            &proposed_guardrail("acme/app", &request, guard),
            &reviewed,
            &incidents,
        )
    }

    fn history() -> Vec<ReviewedChange> {
        vec![
            change("newest", "warn", &["infra/main.tf"], &[]),
            change("unrelated", "safe", &["docs/a.md"], &[]),
            change("failed", "safe", &["docs/b.md"], &["infra/old.tf"]),
            change("innocent", "safe", &["infra/main.tf", "docs/a.md"], &[]),
        ]
    }

    fn replayed(simulation: Simulation) -> Replay {
        let Simulation::Replayed(replay) = simulation else {
            panic!("expected a replay, got {simulation:?}");
        };
        replay
    }

    #[test]
    fn a_replay_names_the_changes_and_what_would_happen_to_them() {
        let replay = replayed(try_on(&["infra"], "policy", history()));
        assert_eq!((replay.changes, replay.safe_changes), (4, 3));
        assert_eq!(replay.safe_affected, 1);
        let rows = replay
            .affected
            .iter()
            .map(|row| (row.title.as_str(), row.before.as_str(), row.after.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [("innocent", "safe", "block"), ("newest", "warn", "block")]
        );
        assert_eq!(replay.affected[0].matched_paths, ["infra/main.tf"]);
        // The change that failed no longer has the file, but it did when it failed.
        assert_eq!((replay.reported, replay.reported_caught), (1, 1));
        assert_eq!(replay.newest, "time of newest");
        assert_eq!(replay.oldest, "time of innocent");
    }

    #[test]
    fn a_lesson_that_misses_its_own_failure_says_so() {
        let replay = replayed(try_on(&["src"], "policy", history()));
        assert!(replay.affected.is_empty());
        assert_eq!((replay.reported, replay.reported_caught), (1, 0));
    }

    #[test]
    fn a_signal_only_warns_and_a_lesson_without_paths_reaches_everything() {
        let replay = replayed(try_on(&[], "signal", history()));
        assert_eq!(replay.affected.len(), 4);
        assert_eq!(replay.severity, "warn");
        assert!(replay.affected.iter().all(|row| row.after == "warn"));
    }

    #[test]
    fn a_guarded_lesson_stops_only_what_touches_its_test() {
        let guard = LessonGuard {
            path: "tests/infra.rs".into(),
            text: "fn plan_is_attached() {}".into(),
            check: String::new(),
        };
        let states = [
            ("kept", "safe", "infra/main.tf", GuardState::Kept),
            ("elsewhere", "safe", "docs/a.md", GuardState::Kept),
            ("removed", "safe", "tests/infra.rs", GuardState::Removed),
            ("unread", "safe", "tests/infra.rs", GuardState::Unread),
        ];
        let changes = states.map(|(name, verdict, path, state)| ReviewedChange {
            guard_state: Some(state),
            ..change(name, verdict, &[path], &[])
        });
        let replay = replayed(try_guarded(
            &["infra"],
            "policy",
            changes.to_vec(),
            Some(guard),
        ));
        assert_eq!((replay.guard_kept, replay.unsure), (1, 1));
        assert_eq!((replay.safe_changes, replay.safe_affected), (4, 1));
        let rows = replay.affected.iter();
        let rows = rows
            .map(|row| (row.title.as_str(), row.after.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(rows, [("removed", "block"), ("unread", "")]);
    }

    #[test]
    fn no_history_is_not_no_effect() {
        assert_eq!(
            try_on(&["infra"], "policy", Vec::new()),
            Simulation::NothingToReplay { unreadable: 0 }
        );
    }
}
