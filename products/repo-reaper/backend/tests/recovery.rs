//! A pull request whose reply was lost, and a run that a restart ended, are both found again.

mod world;

use axum::{
    body::Body,
    extract::State,
    http::{HeaderMap, Request, StatusCode},
    response::IntoResponse,
    Json,
};
use patchhive_product_core::contract::OPERATION_ID_HEADER;
use repo_reaper::{
    db, pipeline,
    recovery::{self, Publication},
    routes::history,
};
use serde_json::Value;
use tower::ServiceExt;
use world::*;

const REPO: &str = "acme/alone";

/// Start a run as HiveCore does, and return its stream.
async fn run(night: &Night, operation: &str) -> String {
    let headers = HeaderMap::from_iter([(
        OPERATION_ID_HEADER.parse().unwrap(),
        operation.parse().unwrap(),
    )]);
    let request = Json(request("direct", REPO));
    let answer = pipeline::run(State(night.state.clone()), headers, request).await;
    let body = axum::body::to_bytes(answer.into_response().into_body(), usize::MAX).await;
    // The next run pushes the same branch.
    let app = night.folder.join("app");
    let _ = std::process::Command::new("git")
        .args(["branch", "--quiet", "-D", "reaper/issue-1"])
        .current_dir(app)
        .status();
    String::from_utf8(body.unwrap().to_vec()).unwrap()
}

/// What HiveCore gets to hear when it asks later.
async fn ask(night: &Night, operation: &str) -> (StatusCode, Value) {
    let request = Request::get(format!("/runs/by-operation/{operation}"));
    let app = history::router().with_state(night.state.clone());
    let answer = app.oneshot(request.body(Body::empty()).unwrap()).await;
    let (head, body) = answer.unwrap().into_parts();
    let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
    (head.status, serde_json::from_slice(&body).unwrap())
}

/// The attempt's status, and its pull request.
fn attempt(run_id: &Value) -> (String, Option<String>) {
    let sql = "SELECT status, pr_url FROM repo_reaper_issue_attempts WHERE run_id=?1";
    let conn = db::get_conn().unwrap();
    conn.query_row(sql, [run_id.as_str()], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
}

fn sql(statement: &str) {
    db::get_conn().unwrap().execute_batch(statement).unwrap();
}

async fn look(night: &Night) {
    sql("UPDATE repo_reaper_publications SET next_look=''");
    recovery::look(&night.state.http).await.unwrap();
}

fn tracked() -> i64 {
    let sql = "SELECT COUNT(*) FROM repo_reaper_pr_tracking";
    let conn = db::get_conn().unwrap();
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

/// One test, because the settings are read once per process.
#[tokio::test]
async fn nothing_that_was_started_is_forgotten() {
    let night = start(true).await;

    // GitHub opens it, fails, and then says that it is there.
    night.world().on_pull = "lost";
    night.world().list = "known";
    let stream = run(&night, "found").await;
    assert!(stream.contains(r#""status":"done""#), "{stream}");
    let (_, found) = ask(&night, "found").await;
    assert_eq!(found["ending"]["total_fixed"], 1, "{found}");
    assert_eq!(tracked(), 1);
    assert!(!recovery::is_uncertain(found["run_id"].as_str().unwrap()).unwrap());

    // GitHub opens it, and can't be asked for a while.
    night.world().list = "down";
    let stream = run(&night, "silent").await;
    assert!(stream.contains(r#""status":"uncertain""#), "{stream}");
    look(&night).await;
    let (_, silent) = ask(&night, "silent").await;
    assert_eq!(silent["ending"]["status"], "uncertain", "{silent}");
    assert_eq!(attempt(&silent["run_id"]).0, "error");
    night.world().list = "known";
    look(&night).await;
    let (_, silent) = ask(&night, "silent").await;
    assert_eq!(silent["ending"]["status"], "done", "{silent}");
    let url = "https://github.com/acme/alone/pull/2".to_string();
    assert_eq!(attempt(&silent["run_id"]), ("fixed".into(), Some(url)));
    assert_eq!(tracked(), 2);

    // GitHub really failed. The branch must not stand in the way of the next attempt.
    night.world().on_pull = "failed";
    night.world().list = "";
    let stream = run(&night, "failed").await;
    assert!(stream.contains(r#""status":"failed""#), "{stream}");
    assert_eq!(night.world().deleted, ["reaper/issue-1"]);
    let (_, failed) = ask(&night, "failed").await;
    assert!(!recovery::is_uncertain(failed["run_id"].as_str().unwrap()).unwrap());

    // The same operation again: it was sent twice, and must not run twice.
    let asked = night.world().asked.len();
    let stream = run(&night, "failed").await;
    assert!(stream.contains(r#""status":"refused""#), "{stream}");
    assert_eq!(night.world().asked.len(), asked);
    let (status, _) = ask(&night, "never-sent").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The process dies: once before it publishes, once in the middle of it.
    for (name, bot) in [("early", None), ("late", Some(BOT))] {
        sql(&format!(
            "INSERT INTO repo_reaper_runs(id,started_at,status,operation_id) VALUES('{name}','2026','running','{name}');
             INSERT INTO repo_reaper_issue_attempts(id,run_id,repo,issue_number,status) VALUES('a-{name}','{name}','{REPO}',1,'running');"
        ));
        let (_, answer) = ask(&night, name).await;
        assert!(answer["ending"].is_null(), "{answer}");
        if let Some(bot) = bot {
            recovery::begin(&Publication {
                attempt_id: format!("a-{name}"),
                run_id: name.into(),
                repo: REPO.into(),
                bot: bot.into(),
                branch: "reaper/issue-1".into(),
                reservation_id: None,
                started_at: chrono::Utc::now(),
            })
            .unwrap();
        }
    }
    assert_eq!(recovery::after_restart().unwrap(), ["early", "late"]);
    let (_, early) = ask(&night, "early").await;
    assert_eq!(early["ending"]["status"], "interrupted", "{early}");
    assert_eq!(early["ending"]["retry"], true);
    assert!(early["ending"]["cost"].is_null(), "nobody knows the cost");

    // GitHub may still be busy with it, so once is not enough to believe that there is nothing.
    look(&night).await;
    assert!(ask(&night, "late").await.1["ending"].is_null());
    look(&night).await;
    let (_, late) = ask(&night, "late").await;
    assert_eq!(late["ending"]["status"], "interrupted", "{late}");
    assert_eq!(night.world().deleted.len(), 2);

    // HiveCore is asked to count a pull request for a day, and then no longer.
    db::record_pr_reservation_commit_pending("slot", "url").unwrap();
    for left in [1, 0] {
        assert_eq!(db::pending_pr_reservation_commits(9).unwrap().len(), 1);
        sql(&format!("UPDATE repo_reaper_pr_reservation_commits SET state_json=json_set(state_json, '$.attempts', {})", 2_879 - left));
        db::record_pr_reservation_commit_failure("slot", "url", "it is down").unwrap();
    }
    assert!(db::pending_pr_reservation_commits(9).unwrap().is_empty());

    assert!(recovery::after_restart().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&night.folder);
}
