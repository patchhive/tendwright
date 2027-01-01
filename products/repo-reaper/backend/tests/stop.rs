//! A person follows a run and stops it while it is at work.

mod world;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use repo_reaper::{
    active_run::{follow_run, stop_run},
    db, pipeline,
};
use serde_json::{json, Value};
use world::*;

/// Start a run on duo/pair, one issue at a time, and stop it while the AI answers `role` for the
/// `nth` time. Returns the end that the stream reports.
async fn stop_while(night: &Night, dry_run: bool, role: &'static str, nth: usize) -> Value {
    forget_pushed_branches(night);
    {
        let mut world = night.world();
        world.asked.clear();
        world.pulls.clear();
        world.comments.clear();
        world.pause = Some((role, nth));
    }
    let mut asked = request("direct", "duo/pair");
    asked.concurrency = 1;
    let state = State(night.state.clone());
    let run = async {
        let answer = if dry_run {
            let answer = pipeline::dry_run(state, Default::default(), Json(asked)).await;
            answer.into_response()
        } else {
            let answer = pipeline::run(state, Default::default(), Json(asked)).await;
            answer.into_response()
        };
        all_of(answer).await
    };
    let stop = async {
        until(|| {
            let world = night.world();
            world.asked.iter().filter(|(who, _)| *who == role).count() == nth
        })
        .await;
        let active = night.state.active_run.describe();
        assert_eq!(active["dry_run"], dry_run);
        assert_eq!(active["stopping"], false);
        let run_id = active["run_id"].as_str().unwrap().to_string();
        // A page that opens now, in the middle of the run.
        let late = tokio::spawn(all_of(follow(night, &run_id).await));
        assert_eq!(
            follow(night, "another").await.status(),
            StatusCode::NOT_FOUND
        );

        let (status, answer) = press_stop(night, "another").await;
        assert_eq!(status, StatusCode::CONFLICT, "{answer}");
        assert_eq!(night.state.active_run.describe()["stopping"], false);
        // Twice is the same as once.
        for _ in 0..2 {
            let (status, answer) = press_stop(night, &run_id).await;
            assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
        }
        assert_eq!(night.state.active_run.describe()["stopping"], true);
        night.world().pause = None;
        (run_id, late.await.unwrap())
    };
    let (shown, (run_id, late)) = tokio::join!(run, stop);
    assert_eq!(late, shown, "a later page gets the same, from the start");
    assert_eq!(follow(night, &run_id).await.status(), StatusCode::NOT_FOUND);

    let (_, end) = shown.rsplit_once("event: done\ndata: ").expect("an end");
    let end: Value = serde_json::from_str(end.trim()).unwrap();
    assert_eq!(end["run_id"], run_id.as_str());
    assert!(
        !night.state.active_run.is_active(),
        "the next run may start"
    );
    assert_eq!(press_stop(night, &run_id).await.0, StatusCode::CONFLICT);

    let conn = db::get_conn().unwrap();
    let saved = conn
        .query_row(
            "SELECT status, ending_json FROM repo_reaper_runs WHERE id=?1",
            [&run_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .unwrap();
    assert_eq!(saved.0, end["status"].as_str().unwrap());
    assert_eq!(serde_json::from_str::<Value>(&saved.1).unwrap(), end);
    let sql = "SELECT COUNT(*) FROM repo_reaper_run_artifacts WHERE run_id=?1 AND phase='stop'";
    let stops: i64 = conn.query_row(sql, [&run_id], |row| row.get(0)).unwrap();
    assert_eq!(stops, 1, "the history says once that somebody asked");
    end
}

async fn follow(night: &Night, run_id: &str) -> Response {
    follow_run(State(night.state.clone()), Path(run_id.into())).await
}

async fn all_of(answer: Response) -> String {
    let body = axum::body::to_bytes(answer.into_body(), usize::MAX).await;
    String::from_utf8(body.unwrap().to_vec()).unwrap()
}

async fn press_stop(night: &Night, run_id: &str) -> (StatusCode, Value) {
    let (status, Json(answer)) = stop_run(State(night.state.clone()), Path(run_id.into())).await;
    (status, answer)
}

fn attempts(end: &Value) -> Vec<(String, Option<String>)> {
    let conn = db::get_conn().unwrap();
    let sql = "SELECT status, skip_reason FROM repo_reaper_issue_attempts WHERE run_id=?1 ORDER BY started_at";
    let mut rows = conn.prepare(sql).unwrap();
    let rows = rows.query_map([end["run_id"].as_str().unwrap()], |row| {
        Ok((row.get(0)?, row.get(1)?))
    });
    rows.unwrap().map(Result::unwrap).collect()
}

/// The run says what it was started with, and each agent which issue it works on.
fn a_page_can_tell_the_issues_apart(shown: &str) {
    let events = shown.split("\n\n").filter_map(|event| {
        let (name, data) = event.strip_prefix("event: ")?.split_once("\ndata: ")?;
        Some((name, serde_json::from_str::<Value>(data).unwrap()))
    });
    let mut worked_on = std::collections::BTreeSet::new();
    let mut started = 0;
    for (name, data) in events {
        match name {
            "run_started" => {
                started += 1;
                assert_eq!(data["settings"]["target_repo"], "duo/pair");
                assert_eq!(data["settings"]["concurrency"], 9);
            }
            "agent_log" if data["role"] == "scout" => assert!(data["issue"].is_null()),
            "agent_log" => {
                assert_eq!(data["issue"]["repo"], "duo/pair", "{data}");
                worked_on.insert(data["issue"]["number"].as_i64().unwrap());
            }
            "agent_status" if data["agent_id"] != "scout" => {
                assert!(data["issue"]["id"].is_i64() || data["issue"]["id"].is_string());
            }
            _ => {}
        }
    }
    assert_eq!(started, 1);
    assert_eq!(Vec::from_iter(worked_on), [1, 2]);
}

/// One test, because the settings are read once per process.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop() {
    let night = start(true).await;
    let cancelled = ("skipped".to_string(), Some("cancelled".to_string()));
    let fixed = ("fixed".to_string(), None);

    // While issues are scored: nothing is attempted, and nobody sees a comment.
    let end = stop_while(&night, false, "scout", 2).await;
    assert_eq!(end["status"], "cancelled");
    assert_eq!(end["reason"], "A person stopped this run.");
    assert_eq!(end["retry"], false);
    assert!(attempts(&end).is_empty());
    assert!(night.world().comments.is_empty());

    // At every step of the first attempt: it ends there, and the second never starts.
    for role in ["judge", "reaper", "smith"] {
        let end = stop_while(&night, false, role, 1).await;
        assert_eq!(end["status"], "cancelled", "{role}");
        assert_eq!(end["total_fixed"], 0, "{role}");
        assert_eq!(attempts(&end), std::slice::from_ref(&cancelled), "{role}");
        let world = night.world();
        assert!(world.pulls.is_empty(), "{role}");
        let [comment] = world.by_bot("duo/pair#1")[..] else {
            panic!("{role}: one comment, kept up to date");
        };
        assert!(comment.contains("was cancelled"), "{role}: {comment}");
        assert!(world.by_bot("duo/pair#2").is_empty(), "{role}");
    }

    // A pull request from before the stop still counts.
    let end = stop_while(&night, false, "reaper", 2).await;
    assert_eq!(end["status"], "cancelled");
    assert_eq!(end["total_fixed"], 1);
    assert_eq!(attempts(&end), [fixed, cancelled]);
    assert_eq!(night.world().pulls.len(), 1);

    // A dry run keeps what it found, and asks the AI for no report.
    let end = stop_while(&night, true, "scout", 2).await;
    assert_eq!(end["status"], "cancelled");
    assert_eq!(end["dry_run"], true);
    let asked = night.world().asked.len();
    assert_eq!(asked, 2, "only the scores");
    let conn = db::get_conn().unwrap();
    let sql = "SELECT issues_json FROM repo_reaper_dry_stalk_runs WHERE run_id=?1";
    let found: String = conn
        .query_row(sql, [end["run_id"].as_str().unwrap()], |row| row.get(0))
        .unwrap();
    assert!(found.contains("\"fixability_score\":90"), "{found}");
    drop(conn);

    // A dry run keeps to its budget too. This one is too small for a single question.
    let asked = night.world().asked.len();
    let mut poor = request("direct", "duo/pair");
    poor.cost_budget_usd = 0.000001;
    let answer = pipeline::dry_run(State(night.state.clone()), Default::default(), Json(poor));
    let shown = all_of(answer.await.into_response()).await;
    assert!(shown.contains("AI cost budget exhausted"), "{shown}");
    assert!(shown.contains("\"status\":\"partial\""), "{shown}");
    assert_eq!(night.world().asked.len(), asked);

    // Nothing of it stays behind for the next run.
    forget_pushed_branches(&night);
    night.world().pulls.clear();
    let shown = night.press_run("direct", "duo/pair").await;
    assert!(shown.contains("\"status\":\"done\""), "{shown}");
    assert_eq!(night.world().pulls.len(), 2);
    a_page_can_tell_the_issues_apart(&shown);
    assert_eq!(night.state.active_run.describe(), json!(null));
    std::fs::remove_dir_all(night.folder).unwrap();
}
