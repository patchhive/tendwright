// lessons.rs - Which FailGuard lessons still hold a pull request

use std::{future::Future, pin::Pin};

use patchhive_github_pr::GitHubCommitHealth;
use patchhive_product_core::lesson_guard::{CheckState, GuardResult, GuardState};
use patchhive_product_core::repo_memory::{
    report_guard_results, ChangeIdentity, FailGuardGuardrailMatch, GuardResultsRequest,
};
use patchhive_trust_gate_engine::{diff::FilePatch, guard::state_at_head};
use reqwest::Client;

use crate::github::{self, GitHubMergeContext};

/// Looks at the test of each lesson that has one, tells RepoMemory what it found, and
/// returns a line for each lesson that a person still has to look at.
pub async fn check_lessons(
    client: &Client,
    context: &GitHubMergeContext,
    change: ChangeIdentity,
    patches: &[FilePatch],
    lessons: &[FailGuardGuardrailMatch],
) -> Vec<String> {
    let (repo, head) = (&context.pr.repo, &context.pr.head_sha);
    let read_file = |path: String| {
        Box::pin(async move { github::fetch_file(client, repo, &path, head).await })
            as Pin<Box<dyn Future<Output = _> + Send>>
    };
    let mut results = Vec::new();
    let mut warnings = Vec::new();
    for lesson in lessons {
        let result = match &lesson.guard {
            Some(guard) => Some(GuardResult {
                guardrail_id: lesson.guardrail_id.clone(),
                guard: state_at_head(guard, patches, &read_file).await,
                check: check_state(&guard.check, &context.commit_health),
            }),
            None => None,
        };
        warnings.extend(lesson_warning(lesson, result.as_ref()));
        results.extend(result);
    }
    if !results.is_empty() {
        let request = GuardResultsRequest {
            repo: repo.clone(),
            change,
            results,
        };
        if let Err(error) = report_guard_results(client, &request).await {
            tracing::warn!("MergeKeeper could not record what lessons' tests showed: {error:#}");
        }
    }
    warnings
}

/// A check that was cancelled or skipped did not run the test, so it counts as missing.
fn check_state(name: &str, health: &GitHubCommitHealth) -> CheckState {
    if name.is_empty() {
        return CheckState::Missing;
    }
    let runs = health.check_runs.iter().filter(|run| run.name == name);
    let runs = runs.map(|run| match (run.status.as_str(), run.conclusion.as_str()) {
        ("completed", "success") => CheckState::Passed,
        ("completed", "failure") => CheckState::Failed,
        ("completed", _) => CheckState::Missing,
        _ => CheckState::Pending,
    });
    let statuses = health
        .statuses
        .iter()
        .filter(|status| status.context == name);
    let statuses = statuses.map(|status| match status.state.as_str() {
        "success" => CheckState::Passed,
        "failure" => CheckState::Failed,
        "pending" => CheckState::Pending,
        _ => CheckState::Missing,
    });
    // Two workflows can use one name. Only one of them may run the test.
    let found = runs.chain(statuses).collect::<Vec<_>>();
    [CheckState::Failed, CheckState::Pending, CheckState::Missing]
        .into_iter()
        .find(|state| found.contains(state))
        .unwrap_or(if found.is_empty() {
            CheckState::Missing
        } else {
            CheckState::Passed
        })
}

/// `None` when the lesson was followed: its test is there and passed.
fn lesson_warning(
    lesson: &FailGuardGuardrailMatch,
    result: Option<&GuardResult>,
) -> Option<String> {
    let title = &lesson.title;
    let (Some(guard), Some(result)) = (&lesson.guard, result) else {
        return Some(format!("{title}: {}", lesson.instruction));
    };
    let (path, check) = (&guard.path, &guard.check);
    let reason = match (result.guard, result.check) {
        (GuardState::Kept, CheckState::Passed) => return None,
        (GuardState::Kept, CheckState::Failed) => format!("the check {check} failed."),
        (GuardState::Kept, CheckState::Pending) => format!("the check {check} is still running."),
        (GuardState::Kept, CheckState::Missing) if check.is_empty() => {
            "its test is there, but the lesson does not name the check that runs it.".into()
        }
        (GuardState::Kept, CheckState::Missing) => {
            format!("the check {check} has no result on this commit.")
        }
        (GuardState::Changed, _) => format!(
            "its test is not in {path} as it was saved. Check the edit, update the branch, or update the test that is saved with the lesson."
        ),
        (GuardState::Removed, _) => format!("the change removes its test from {path}."),
        (GuardState::Unread, _) => format!("{path} could not be read to look for its test."),
    };
    Some(format!("{title}: {reason} {}", lesson.instruction))
}

#[cfg(test)]
mod tests {
    use super::*;
    use patchhive_github_pr::{GitHubCheckRunSummary, GitHubStatusContext};
    use patchhive_product_core::lesson_guard::LessonGuard;

    fn health(runs: &[(&str, &str, &str)], status: Option<&str>) -> GitHubCommitHealth {
        let runs = runs
            .iter()
            .map(|(name, status, conclusion)| GitHubCheckRunSummary {
                name: (*name).into(),
                status: (*status).into(),
                conclusion: (*conclusion).into(),
                ..Default::default()
            });
        let statuses = status.into_iter().map(|state| GitHubStatusContext {
            context: "rust".into(),
            state: state.into(),
            ..Default::default()
        });
        GitHubCommitHealth {
            check_runs: runs.collect(),
            statuses: statuses.collect(),
            ..Default::default()
        }
    }

    #[test]
    fn only_a_finished_run_of_the_named_check_counts() {
        let passed = ("rust", "completed", "success");
        let state = |runs: &[_], status| check_state("rust", &health(runs, status));
        assert_eq!(state(&[passed], None), CheckState::Passed);
        assert_eq!(state(&[], Some("success")), CheckState::Passed);
        assert_eq!(
            state(&[passed, ("rust", "completed", "failure")], None),
            CheckState::Failed
        );
        assert_eq!(
            state(&[passed, ("rust", "in_progress", "")], None),
            CheckState::Pending
        );
        assert_eq!(
            state(&[("rust", "completed", "skipped")], None),
            CheckState::Missing
        );
        assert_eq!(
            state(&[("rust-lint", "completed", "success")], None),
            CheckState::Missing
        );
        assert_eq!(
            check_state("", &health(&[passed], None)),
            CheckState::Missing
        );
    }

    #[test]
    fn a_lesson_stops_holding_only_when_its_test_is_there_and_passed() {
        let mut lesson = FailGuardGuardrailMatch {
            title: "Whole cents".into(),
            guard: Some(LessonGuard::default()),
            ..Default::default()
        };
        for guard in [
            GuardState::Kept,
            GuardState::Changed,
            GuardState::Removed,
            GuardState::Unread,
        ] {
            for check in [
                CheckState::Passed,
                CheckState::Failed,
                CheckState::Pending,
                CheckState::Missing,
            ] {
                let result = GuardResult {
                    guardrail_id: String::new(),
                    guard,
                    check,
                };
                let followed = guard == GuardState::Kept && check == CheckState::Passed;
                let warning = lesson_warning(&lesson, Some(&result));
                assert_eq!(warning.is_none(), followed, "{guard:?} {check:?}");
            }
        }
        lesson.guard = None;
        assert!(lesson_warning(&lesson, None).is_some());
    }
}
