// guardrail_lifecycle_tests.rs - The life of a guardrail, through the real handlers and database

use std::sync::Once;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::json;

use super::failguard::build_failguard_candidate;
use super::{
    backfill_promoted_guardrails, capture_failguard_lesson, context, curate_memory,
    promote_failguard_candidate, restore_failguard_guardrail, retire_failguard_guardrail,
};
use crate::{
    db,
    models::{FailGuardCandidate, FailGuardGuardrail},
    state::AppState,
};

const BLOCKED_PATHS: &str = "TrustGate BLOCK: Blocked file paths";

/// Every test shares one database file, so each uses repositories of its own.
pub(super) fn database() {
    static READY: Once = Once::new();
    READY.call_once(|| {
        let path = std::env::temp_dir().join(format!("repo-memory-{}.db", uuid::Uuid::new_v4()));
        std::env::set_var("REPO_MEMORY_DB_PATH", &path);
        // Tests run in parallel, and each may hold a connection.
        std::env::set_var("REPO_MEMORY_DB_POOL_SIZE", "64");
        // They also queue to write to this one file. On a slow disk the last in line waits
        // longer than the product's 250 ms limit.
        std::env::set_var("PATCHHIVE_DB_BUSY_TIMEOUT_MS", "10000");
        db::init_db().unwrap();
    });
}

fn candidate(repo: &str, title: &str, paths: &[&str]) -> FailGuardCandidate {
    let candidate = build_failguard_candidate(
        serde_json::from_value(json!({
            "repo": repo, "title": title, "outcome": "It broke.", "affected_paths": paths,
        }))
        .unwrap(),
    );
    db::save_failguard_candidate(&candidate).unwrap();
    candidate
}

async fn promote(
    candidate: &FailGuardCandidate,
    edits: serde_json::Value,
) -> Result<FailGuardGuardrail, StatusCode> {
    promote_failguard_candidate(
        State(AppState::new()),
        Path(candidate.id.clone()),
        Json(serde_json::from_value(edits).unwrap()),
    )
    .await
    .map(|Json(response)| response.guardrail)
    .map_err(|(status, body)| {
        eprintln!("promote refused: {}", body.0);
        status
    })
}

async fn capture(repo: &str, title: &str, path: &str) -> FailGuardGuardrail {
    let request = json!({
        "repo": repo, "title": title, "outcome": "It broke.", "lesson": "Remember.",
        "prevention": format!("Check {path}."), "affected_paths": [path],
    });
    let Ok(Json(response)) = capture_failguard_lesson(
        State(AppState::new()),
        Json(serde_json::from_value(request).unwrap()),
    )
    .await
    else {
        panic!("the lesson was refused");
    };
    response.guardrail
}

/// The lessons TrustGate receives for a change: guardrails, then memories.
async fn applied(repo: &str, path: &str) -> (usize, usize) {
    let request = json!({"repo": repo, "consumer": "trust-gate", "changed_paths": [path]});
    let Ok(Json(response)) = context(Json(serde_json::from_value(request).unwrap())).await else {
        panic!("no context for {repo}");
    };
    (response.guardrails.len(), response.entries.len())
}

/// What an operator would notice changing, in a stable order.
fn saved(repo: &str) -> Vec<(String, String, Vec<String>, String)> {
    let mut rows = db::list_failguard_guardrails(Some(repo), Some("all"))
        .unwrap()
        .into_iter()
        .map(|row| (row.id, row.prevention, row.affected_paths, row.status))
        .collect::<Vec<_>>();
    rows.sort();
    rows
}

/// Puts a promoted candidate back in the shape older versions saved.
fn make_legacy(candidate: &FailGuardCandidate, memory_ref: &str) {
    rusqlite::Connection::open(db::db_path())
        .unwrap()
        .execute(
            "UPDATE failguard_candidates SET status = 'promoted', memory_ref = ?2 WHERE id = ?1",
            [&candidate.id, memory_ref],
        )
        .unwrap();
}

fn save_legacy_guardrail(owner: &FailGuardCandidate, repo: &str, memory_ref: &str) {
    db::save_failguard_guardrail(&FailGuardGuardrail {
        id: format!("guardrail__{memory_ref}"),
        repo: repo.into(),
        candidate_id: owner.id.clone(),
        memory_ref: memory_ref.into(),
        title: owner.title.clone(),
        prevention: "typed by the operator".into(),
        affected_paths: owner.affected_paths.clone(),
        status: "active".into(),
        ..FailGuardGuardrail::default()
    })
    .unwrap();
}

#[tokio::test]
async fn same_titled_lessons_keep_their_own_paths_across_restarts() {
    database();
    let repo = "titles/app";
    let infra = candidate(repo, BLOCKED_PATHS, &["infra/main.tf"]);
    let migrations = candidate(repo, BLOCKED_PATHS, &["migrations/1.sql"]);
    promote(&infra, json!({"prevention": "Ask about infra."}))
        .await
        .unwrap();
    promote(&migrations, json!({"prevention": "Ask about data."}))
        .await
        .unwrap();

    let before = saved(repo);
    assert_eq!(before.len(), 2);
    for _ in 0..2 {
        backfill_promoted_guardrails().unwrap();
        assert_eq!(saved(repo), before);
    }
    assert_eq!(applied(repo, "infra/main.tf").await, (1, 1));
    assert_eq!(applied(repo, "migrations/1.sql").await, (1, 1));
    assert_eq!(applied(repo, "README.md").await, (0, 0));
}

#[tokio::test]
async fn similar_repository_names_never_share_a_guardrail() {
    database();
    let first = capture("similar/bar-baz", "Same title", "a.rs").await;
    let second = capture("similar-bar/baz", "Same title", "b.rs").await;
    assert_ne!(first.id, second.id);
    assert_eq!(saved("similar/bar-baz")[0].2, ["a.rs"]);
    assert_eq!(saved("similar-bar/baz")[0].2, ["b.rs"]);
}

#[tokio::test]
async fn capturing_the_same_title_again_revises_the_lesson() {
    database();
    let first = capture("revise/app", "Same title", "a.rs").await;
    let second = capture("revise/app", "Same title", "b.rs").await;
    assert_eq!(first.id, second.id);
    assert_eq!(saved("revise/app").len(), 1);
    assert_eq!(saved("revise/app")[0].2, ["b.rs"]);
}

#[tokio::test]
async fn a_retired_guardrail_stops_at_once_and_stays_retired() {
    database();
    let repo = "retire/app";
    let lesson = candidate(repo, "Lesson", &["src/a.rs"]);
    let guardrail = promote(&lesson, json!({})).await.unwrap();
    assert_eq!(applied(repo, "src/a.rs").await, (1, 1));

    let id = || Path(guardrail.id.clone());
    let retired = retire_failguard_guardrail(id()).await.unwrap();
    assert_eq!(retired.guardrail.status, "retired");
    assert_eq!(applied(repo, "src/a.rs").await, (0, 0));
    backfill_promoted_guardrails().unwrap();
    assert_eq!(applied(repo, "src/a.rs").await, (0, 0));

    let _ = restore_failguard_guardrail(id()).await.unwrap();
    assert_eq!(applied(repo, "src/a.rs").await, (1, 1));

    let missing = retire_failguard_guardrail(Path("no-such-guardrail".into())).await;
    assert_eq!(missing.unwrap_err().0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn suppressing_the_memory_stops_its_guardrail() {
    database();
    let repo = "suppress/app";
    let guardrail = capture(repo, "Lesson", "src/a.rs").await;
    for (disposition, expected) in [("suppressed", (0, 0)), ("policy", (1, 1))] {
        let update = json!({
            "repo": repo, "memory_ref": guardrail.memory_ref,
            "disposition": disposition, "pinned": disposition == "policy",
        });
        let _ = curate_memory(Json(serde_json::from_value(update).unwrap()))
            .await
            .unwrap();
        assert_eq!(applied(repo, "src/a.rs").await, expected);
    }
}

#[tokio::test]
async fn a_lesson_without_paths_needs_the_whole_repository_confirmed() {
    database();
    let lesson = candidate("wide/app", "Lesson", &[]);
    assert_eq!(
        promote(&lesson, json!({})).await.unwrap_err(),
        StatusCode::BAD_REQUEST
    );
    assert!(saved("wide/app").is_empty());
    promote(&lesson, json!({"whole_repo": true})).await.unwrap();
    assert_eq!(applied("wide/app", "README.md").await.0, 1);
}

#[tokio::test]
async fn an_upgrade_keeps_the_saved_guardrail_and_brings_back_the_replaced_one() {
    database();
    let repo = "upgrade/app";
    let memory_ref = "upgrade-app__failure-pattern__shared";
    let replaced = candidate(repo, BLOCKED_PATHS, &["infra/main.tf"]);
    let unscoped = candidate(repo, BLOCKED_PATHS, &[]);
    let current = candidate(repo, BLOCKED_PATHS, &["migrations/1.sql"]);
    save_legacy_guardrail(&current, repo, memory_ref);
    for lesson in [&replaced, &unscoped, &current] {
        make_legacy(lesson, memory_ref);
    }

    backfill_promoted_guardrails().unwrap();
    let rows = db::list_failguard_guardrails(Some(repo), Some("all")).unwrap();
    let row = |lesson: &FailGuardCandidate| {
        rows.iter()
            .find(|row| row.candidate_id == lesson.id)
            .unwrap()
    };
    assert_eq!(rows.len(), 3);
    assert_eq!(row(&current).prevention, "typed by the operator");
    assert_eq!(row(&current).status, "active");
    assert_eq!(row(&replaced).affected_paths, ["infra/main.tf"]);
    assert_eq!(row(&replaced).status, "active");
    // It would cover every change, so it waits for an operator.
    assert_eq!(row(&unscoped).status, "retired");

    let after_first_start = saved(repo);
    backfill_promoted_guardrails().unwrap();
    assert_eq!(saved(repo), after_first_start);
}

#[tokio::test]
async fn an_upgrade_returns_a_guardrail_to_its_own_repository() {
    database();
    let memory_ref = "swap-bar-baz__failure-pattern__shared";
    let first = candidate("swap/bar-baz", "Lesson", &["a.rs"]);
    let second = candidate("swap-bar/baz", "Lesson", &["b.rs"]);
    save_legacy_guardrail(&second, "swap/bar-baz", memory_ref);
    make_legacy(&first, memory_ref);
    make_legacy(&second, memory_ref);

    backfill_promoted_guardrails().unwrap();
    assert_eq!(saved("swap/bar-baz").len(), 1);
    assert_eq!(saved("swap/bar-baz")[0].2, ["a.rs"]);
    assert_eq!(saved("swap-bar/baz").len(), 1);
    assert_eq!(saved("swap-bar/baz")[0].2, ["b.rs"]);
}

#[tokio::test]
async fn an_upgrade_retires_the_guardrail_of_a_suppressed_memory() {
    database();
    let repo = "quiet/app";
    let lesson = candidate(repo, "Lesson", &["a.rs"]);
    db::save_memory_curation(repo, "quiet-ref", "suppressed", false).unwrap();
    save_legacy_guardrail(&lesson, repo, "quiet-ref");
    make_legacy(&lesson, "quiet-ref");
    backfill_promoted_guardrails().unwrap();
    assert_eq!(saved(repo)[0].3, "retired");
}

#[tokio::test]
async fn a_lesson_applies_under_every_spelling_of_the_repository() {
    database();
    let guardrail = capture("Spelled/App", "Lesson", "a.rs").await;
    for repo in ["spelled/app", "Spelled/App", "SPELLED/APP"] {
        assert_eq!(applied(repo, "a.rs").await, (1, 1));
        assert_eq!(saved(repo).len(), 1);
    }

    // Older versions kept the capitals, and could save one choice under each spelling.
    // All at once, because another test may repair this file's spellings at any time.
    let mut conn = rusqlite::Connection::open(db::db_path()).unwrap();
    let old = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    for table in [
        "memory_runs",
        "memory_entries",
        "failguard_guardrails",
        "memory_curations",
    ] {
        old.execute(
            &format!("UPDATE {table} SET repo = 'Spelled/App' WHERE repo = 'spelled/app'"),
            [],
        )
        .unwrap();
    }
    old.execute(
        "INSERT INTO memory_curations VALUES ('spelled/app', ?1, 'suppressed', 0, '2020-01-01 00:00:00')",
        [&guardrail.memory_ref],
    )
    .unwrap();
    old.commit().unwrap();
    db::init_db().unwrap();
    backfill_promoted_guardrails().unwrap();
    assert_eq!(applied("spelled/app", "a.rs").await, (1, 1));
}

#[test]
fn a_guard_reaches_the_products_and_survives_a_revision() {
    use patchhive_product_core::lesson_guard::LessonGuard;

    database();
    let repo = "acme/guarded-lesson";
    let mut request: crate::models::FailGuardLessonRequest = serde_json::from_value(json!({
        "repo": repo, "title": "Whole cents", "outcome": "Bills were wrong.",
        "lesson": "Round once.", "prevention": "Keep cents whole.",
        "affected_paths": ["src/bill.rs"],
        "guard": { "path": "tests/bill.rs", "text": "#[test]\nfn cents_stay_whole() {}" },
    }))
    .unwrap();
    let save = |request: &crate::models::FailGuardLessonRequest| {
        super::failguard::save_failguard_lesson(request.clone(), "").unwrap()
    };
    let guardrail = save(&request).guardrail;
    let matched = |consumer: &str, path: &str| {
        let paths = [path.to_string()];
        let saved = db::list_failguard_guardrails(Some(repo), Some("active")).unwrap();
        super::failguard::match_failguard_guardrails(saved, repo, consumer, &paths, "", "")
            .unwrap()
            .into_iter()
            .next()
    };
    let for_trust_gate = matched("trust-gate", "tests/bill.rs").expect("the test is in scope");
    assert_eq!(for_trust_gate.guard, request.guard);
    let for_reaper = matched("repo-reaper", "src/bill.rs").unwrap();
    assert!(for_reaper.instruction.contains("fn cents_stay_whole() {}"));

    // Capturing the lesson again without a test does not lose the one it has.
    request.guard = None;
    save(&request);
    assert!(matched("trust-gate", "src/bill.rs")
        .unwrap()
        .guard
        .is_some());

    db::set_guard(&guardrail.id, None).unwrap();
    assert_eq!(
        matched("trust-gate", "src/bill.rs").unwrap().guard,
        None::<LessonGuard>
    );
    assert!(matched("trust-gate", "tests/bill.rs").is_none());
}
