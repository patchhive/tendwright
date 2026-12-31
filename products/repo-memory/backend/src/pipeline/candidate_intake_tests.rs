// candidate_intake_tests.rs - Repeated reports, through the real handler and database

use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::json;

use super::guardrail_lifecycle_tests::database;
use super::{
    create_failguard_candidate, dismiss_failguard_candidate, promote_failguard_candidate,
    reopen_failguard_candidate,
};
use crate::{db, models::FailGuardCandidate, state::AppState};

async fn report(repo: &str, source: &str) -> FailGuardCandidate {
    let request = json!({
        "repo": repo, "source_type": "trustgate-block", "source_ref": source,
        "title": "TrustGate BLOCK: Blocked file paths", "outcome": "It broke.",
        "affected_paths": ["infra/main.tf"],
    });
    let response = create_failguard_candidate(
        State(AppState::new()),
        Json(serde_json::from_value(request).unwrap()),
    )
    .await;
    let Ok(Json(response)) = response else {
        panic!("the report was refused");
    };
    response.candidate
}

async fn dismiss(id: &str) {
    let request = serde_json::from_value(json!({"reason": "Noise."})).unwrap();
    let _ = dismiss_failguard_candidate(Path(id.into()), Json(request))
        .await
        .unwrap();
}

async fn promote(id: &str) -> String {
    let request = serde_json::from_value(json!({})).unwrap();
    let Json(response) =
        promote_failguard_candidate(State(AppState::new()), Path(id.into()), Json(request))
            .await
            .unwrap();
    response.guardrail.id
}

fn all(repo: &str) -> Vec<FailGuardCandidate> {
    db::list_failguard_candidates(Some(repo), Some("all")).unwrap()
}

fn recurrences(guardrail: &str) -> u32 {
    db::get_failguard_guardrail(guardrail)
        .unwrap()
        .unwrap()
        .recurrence_count
}

#[tokio::test]
async fn one_pull_request_counts_once_and_another_counts_again() {
    database();
    let repo = "count/app";
    for (source, expected) in [
        ("pr-1", 1),
        ("pr-1", 1),
        ("pr-2", 2),
        ("pr-1", 2),
        ("pr-2", 2),
        ("pr-3", 3),
        // Nothing says that these are the same failure.
        ("", 4),
        ("", 5),
    ] {
        assert_eq!(report(repo, source).await.occurrence_count, expected);
    }
    assert_eq!(all(repo).len(), 1);
}

#[tokio::test]
async fn a_dismissed_candidate_stays_dismissed_and_keeps_counting() {
    database();
    let repo = "dismiss/app";
    let id = report(repo, "pr-1").await.id;
    dismiss(&id).await;
    report(repo, "pr-1").await;
    let seen = report(repo, "pr-2").await;
    assert_eq!((seen.id.as_str(), seen.occurrence_count), (id.as_str(), 2));
    assert_eq!(seen.status, "dismissed");
    assert_eq!(seen.resolution_note, "Noise.");
    assert_eq!(all(repo).len(), 1);

    let _ = reopen_failguard_candidate(Path(id.clone())).await.unwrap();
    assert_eq!(all(repo)[0].status, "open");
    assert!(reopen_failguard_candidate(Path(id)).await.is_err());
}

#[tokio::test]
async fn only_a_new_failure_is_a_recurrence_of_a_lesson() {
    database();
    let repo = "recur/app";
    let first = report(repo, "pr-1").await.id;
    let guardrail = promote(&first).await;
    assert_eq!(report(repo, "pr-1").await.id, first);
    assert_eq!((all(repo).len(), recurrences(&guardrail)), (1, 0));

    let second = report(repo, "pr-2").await;
    assert_eq!(second.recurrence_of, guardrail);
    report(repo, "pr-2").await;
    assert_eq!((all(repo).len(), recurrences(&guardrail)), (2, 1));

    // Dismissing the review item does not stop the lesson from counting.
    dismiss(&second.id).await;
    report(repo, "pr-3").await;
    assert_eq!((all(repo).len(), recurrences(&guardrail)), (2, 2));
}

#[tokio::test]
async fn a_failure_that_returns_after_a_promotion_is_reviewed_again() {
    database();
    let repo = "again/app";
    let first = report(repo, "pr-1").await.id;
    dismiss(&first).await;
    let _ = reopen_failguard_candidate(Path(first.clone()))
        .await
        .unwrap();
    promote(&first).await;
    assert_eq!(report(repo, "pr-2").await.status, "open");
}

#[tokio::test]
async fn reports_that_arrive_together_make_one_candidate() {
    database();
    let repo = "parallel/app";
    let reports = (0..12).map(|number| {
        tokio::spawn(async move {
            report(repo, &format!("pr-{}", number % 4)).await;
        })
    });
    for task in reports.collect::<Vec<_>>() {
        task.await.unwrap();
    }
    assert_eq!(all(repo).len(), 1);
    assert_eq!(all(repo)[0].occurrence_count, 4);
}

#[tokio::test]
async fn an_upgrade_remembers_the_source_that_was_saved() {
    database();
    let repo = "older/app";
    let id = report(repo, "pr-1").await.id;
    rusqlite::Connection::open(db::db_path())
        .unwrap()
        .execute(
            "DELETE FROM failguard_incidents WHERE candidate_id = ?1",
            [&id],
        )
        .unwrap();
    db::init_db().unwrap();
    assert_eq!(report(repo, "pr-1").await.occurrence_count, 1);
}
