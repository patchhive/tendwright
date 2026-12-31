// outcomes_tests.rs - What becomes of a match, through the real handlers and database

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};

use super::guardrail_lifecycle_tests::database;
use super::outcomes::{OutcomeListResponse, OutcomeQuery};
use super::{
    capture_failguard_lesson, context, create_failguard_candidate, decide_failguard_outcome,
    failguard_guardrails, failguard_outcomes, promote_failguard_candidate, report_change_result,
    report_guard_results,
};
use crate::{
    db::{DecidedBy, FailGuardOutcome, OutcomeState},
    state::AppState,
};

const LESSON_FILE: &str = "infra/main.tf";

fn parse<T: serde::de::DeserializeOwned>(value: Value) -> Json<T> {
    Json(serde_json::from_value(value).unwrap())
}

async fn lesson(repo: &str) {
    database();
    let request = parse(json!({
        "repo": repo, "title": "Plan before apply", "outcome": "It broke.", "lesson": "Plan.",
        "prevention": "Attach a plan.", "affected_paths": [LESSON_FILE],
    }));
    assert!(capture_failguard_lesson(State(AppState::new()), request)
        .await
        .is_ok());
}

async fn check(repo: &str, consumer: &str, change: Value, paths: &[&str]) {
    let request = parse(json!({
        "repo": repo, "consumer": consumer, "changed_paths": paths, "change": change,
    }));
    assert!(context(request).await.is_ok());
}

async fn trust_gate(repo: &str, revision: &str, paths: &[&str]) {
    let change = json!({"change_ref": "pr-1", "revision": revision, "title": "#1 Title"});
    check(repo, "trust-gate", change, paths).await;
}

async fn list(repo: &str) -> OutcomeListResponse {
    let query = OutcomeQuery {
        repo: Some(repo.to_uppercase()),
        guardrail_id: None,
        limit: None,
    };
    let Ok(Json(response)) = failguard_outcomes(Query(query)).await else {
        panic!("no outcomes for {repo}");
    };
    response
}

async fn only(repo: &str) -> FailGuardOutcome {
    let mut outcomes = list(repo).await.outcomes;
    assert_eq!(outcomes.len(), 1);
    outcomes.remove(0)
}

async fn state(repo: &str) -> (OutcomeState, DecidedBy) {
    let outcome = only(repo).await;
    (outcome.state, outcome.decided_by)
}

async fn decide(repo: &str, state: &str) -> StatusCode {
    let id = only(repo).await.id;
    match decide_failguard_outcome(Path(id), parse(json!({"state": state, "note": "Why."}))).await {
        Ok(_) => StatusCode::OK,
        Err((status, _)) => status,
    }
}

async fn result(repo: &str, result: &str) -> u64 {
    let request = parse(json!({"repo": repo, "change_ref": "pr-1", "result": result}));
    report_change_result(request).await.unwrap().0["records"]
        .as_u64()
        .unwrap()
}

#[tokio::test]
async fn a_change_has_one_record_however_often_it_is_checked() {
    let repo = "outcomes/once";
    lesson(repo).await;
    for revision in ["a", "a", "b"] {
        trust_gate(repo, revision, &[LESSON_FILE]).await;
    }
    check(
        repo,
        "merge-keeper",
        json!({"change_ref": "pr-1"}),
        &[LESSON_FILE],
    )
    .await;
    // Advice before there is a change, and a change the lesson has nothing to do with.
    check(repo, "repo-reaper", Value::Null, &[LESSON_FILE]).await;
    check(
        repo,
        "trust-gate",
        json!({"change_ref": "pr-2"}),
        &["docs/a.md"],
    )
    .await;

    let outcome = only(repo).await;
    assert_eq!(outcome.state, OutcomeState::Matched);
    assert_eq!(outcome.matched_paths, [LESSON_FILE]);
    assert_eq!(
        (outcome.revision.as_str(), outcome.lesson.as_str()),
        ("b", "Plan before apply")
    );
    assert_eq!(outcome.change_title, "#1 Title");

    let query = parse::<Value>(json!({"repo": repo}));
    let query = Query(serde_json::from_value(query.0).unwrap());
    let guardrails = failguard_guardrails(query).await.unwrap().0.guardrails;
    assert_eq!(guardrails[0].outcomes[&OutcomeState::Matched], 1);
}

#[tokio::test]
async fn dropping_the_file_corrects_only_a_change_that_needed_it() {
    let repo = "outcomes/corrected";
    lesson(repo).await;
    trust_gate(repo, "a", &[LESSON_FILE]).await;
    trust_gate(repo, "b", &["docs/a.md"]).await;
    // Nobody said that the change was wrong, so this proves nothing.
    assert_eq!(state(repo).await, (OutcomeState::Matched, DecidedBy::None));
    assert!(!only(repo).await.still_matches);

    trust_gate(repo, "c", &[LESSON_FILE]).await;
    decide(repo, "intervention").await;
    // The same commit seen differently is not a correction.
    trust_gate(repo, "c", &["docs/a.md"]).await;
    check(
        repo,
        "merge-keeper",
        json!({"change_ref": "pr-1"}),
        &["docs/a.md"],
    )
    .await;
    assert_eq!(
        state(repo).await,
        (OutcomeState::Intervention, DecidedBy::Person)
    );

    trust_gate(repo, "d", &["docs/a.md"]).await;
    assert_eq!(
        state(repo).await,
        (OutcomeState::Corrected, DecidedBy::Recheck)
    );
    trust_gate(repo, "e", &[LESSON_FILE]).await;
    assert_eq!(state(repo).await.0, OutcomeState::Intervention);
}

#[tokio::test]
async fn new_commits_take_back_that_a_change_followed_the_lesson() {
    let repo = "outcomes/compliant";
    lesson(repo).await;
    trust_gate(repo, "a", &[LESSON_FILE]).await;
    decide(repo, "compliant").await;
    trust_gate(repo, "a", &[LESSON_FILE]).await;
    assert_eq!(
        state(repo).await,
        (OutcomeState::Compliant, DecidedBy::Person)
    );
    trust_gate(repo, "b", &[LESSON_FILE]).await;
    assert_eq!(state(repo).await, (OutcomeState::Matched, DecidedBy::None));
    assert_eq!(
        only(repo).await.note,
        "Was compliant until new commits arrived. Why."
    );

    decide(repo, "false_positive").await;
    trust_gate(repo, "c", &[LESSON_FILE]).await;
    assert_eq!(state(repo).await.0, OutcomeState::FalsePositive);
}

#[tokio::test]
async fn a_pull_request_that_is_dropped_ends_the_intervention() {
    let repo = "outcomes/closed";
    lesson(repo).await;
    trust_gate(repo, "a", &[LESSON_FILE]).await;
    assert_eq!(result(repo, "merged").await, 1);
    // A merge alone does not say whether the lesson was followed.
    assert_eq!(state(repo).await, (OutcomeState::Matched, DecidedBy::None));

    result(repo, "reopened").await;
    decide(repo, "intervention").await;
    result(repo, "closed_unmerged").await;
    assert_eq!(
        state(repo).await,
        (OutcomeState::Abandoned, DecidedBy::PullRequest)
    );
    result(repo, "reopened").await;
    assert_eq!(state(repo).await.0, OutcomeState::Intervention);
    assert_eq!(only(repo).await.change_result, None);
    assert_eq!(result("outcomes/unknown", "merged").await, 0);
}

#[tokio::test]
async fn a_repeat_that_no_lesson_matched_is_a_miss() {
    database();
    let repo = "outcomes/missed";
    let report = |source: &'static str, path: &'static str| {
        create_failguard_candidate(
            State(AppState::new()),
            parse(json!({
                "repo": repo, "source_type": "trustgate-block", "source_ref": source,
                "title": "Blocked file paths", "outcome": "It broke.", "affected_paths": [path],
            })),
        )
    };
    let Ok(Json(first)) = report("pr-0", LESSON_FILE).await else {
        panic!("the report was refused");
    };
    let narrowed = parse(json!({"affected_paths": ["infra/network/vpc.tf"]}));
    let promoted =
        promote_failguard_candidate(State(AppState::new()), Path(first.candidate.id), narrowed)
            .await;
    assert!(promoted.is_ok());

    // The lesson matched this one, so it was not missed.
    trust_gate(repo, "a", &["infra/network/vpc.tf"]).await;
    assert!(report("pr-1", "infra/network/vpc.tf").await.is_ok());
    assert_eq!(state(repo).await.0, OutcomeState::Matched);

    assert!(report("pr-2", LESSON_FILE).await.is_ok());
    assert!(report("pr-2", LESSON_FILE).await.is_ok());
    let listed = list(repo).await;
    assert_eq!(listed.counts[&OutcomeState::Missed], 1);
    let missed = &listed.outcomes[0];
    assert_eq!(
        (missed.state, missed.change_ref.as_str()),
        (OutcomeState::Missed, "pr-2")
    );

    let request = || parse(json!({"state": "compliant"}));
    let refused = decide_failguard_outcome(Path(missed.id.clone()), request()).await;
    assert_eq!(refused.unwrap_err().0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_miss_cannot_be_chosen() {
    let repo = "outcomes/chosen";
    lesson(repo).await;
    trust_gate(repo, "a", &[LESSON_FILE]).await;
    assert_eq!(decide(repo, "missed").await, StatusCode::BAD_REQUEST);
    decide(repo, "overridden").await;
    decide(repo, "matched").await;
    assert_eq!(state(repo).await, (OutcomeState::Matched, DecidedBy::None));
}

async fn test_ran(
    repo: &str,
    revision: &str,
    guard: &str,
    check: &str,
) -> (OutcomeState, DecidedBy) {
    let request = parse(json!({
        "repo": repo, "change": {"change_ref": "pr-1", "revision": revision},
        "results": [{"guardrail_id": only(repo).await.guardrail_id, "guard": guard, "check": check}],
    }));
    assert!(report_guard_results(request).await.is_ok());
    state(repo).await
}

#[tokio::test]
async fn a_lessons_test_decides_only_when_it_gives_an_answer() {
    let repo = "outcomes/test-decides";
    lesson(repo).await;
    trust_gate(repo, "a", &[LESSON_FILE]).await;
    let open = (OutcomeState::Matched, DecidedBy::None);
    for (guard, check) in [
        ("kept", "pending"),
        ("kept", "missing"),
        ("changed", "passed"),
        ("changed", "failed"),
        ("unread", "passed"),
    ] {
        assert_eq!(
            test_ran(repo, "a", guard, check).await,
            open,
            "{guard} {check}"
        );
    }
    let compliant = (OutcomeState::Compliant, DecidedBy::Check);
    let needs_fix = (OutcomeState::Intervention, DecidedBy::Check);
    assert_eq!(test_ran(repo, "a", "kept", "passed").await, compliant);
    // A new run of the same check has no result yet.
    assert_eq!(test_ran(repo, "a", "kept", "pending").await, compliant);
    // A late report about another commit.
    assert_eq!(test_ran(repo, "old", "removed", "passed").await, compliant);
    // The check was flaky. That is no fix.
    assert_eq!(test_ran(repo, "a", "kept", "failed").await, needs_fix);
    assert_eq!(test_ran(repo, "a", "kept", "passed").await, compliant);

    trust_gate(repo, "b", &[LESSON_FILE]).await;
    assert_eq!(state(repo).await, open);
    assert_eq!(test_ran(repo, "b", "removed", "passed").await, needs_fix);
    trust_gate(repo, "c", &[LESSON_FILE]).await;
    assert_eq!(state(repo).await, open);
    let corrected = (OutcomeState::Corrected, DecidedBy::Check);
    assert_eq!(test_ran(repo, "c", "kept", "passed").await, corrected);
}

#[tokio::test]
async fn a_lessons_test_does_not_overrule_a_person() {
    let repo = "outcomes/test-and-person";
    lesson(repo).await;
    trust_gate(repo, "a", &[LESSON_FILE]).await;
    test_ran(repo, "a", "kept", "failed").await;
    decide(repo, "false_positive").await;
    let person = (OutcomeState::FalsePositive, DecidedBy::Person);
    assert_eq!(test_ran(repo, "a", "kept", "failed").await, person);
    trust_gate(repo, "b", &[LESSON_FILE]).await;
    assert_eq!(test_ran(repo, "b", "removed", "passed").await, person);
    // Until the person takes it back.
    decide(repo, "matched").await;
    let needs_fix = (OutcomeState::Intervention, DecidedBy::Check);
    assert_eq!(test_ran(repo, "b", "removed", "passed").await, needs_fix);

    result(repo, "closed_unmerged").await;
    let dropped = (OutcomeState::Abandoned, DecidedBy::PullRequest);
    assert_eq!(state(repo).await, dropped);
    // GitHub still reports checks after that.
    assert_eq!(test_ran(repo, "b", "removed", "passed").await, dropped);
}
