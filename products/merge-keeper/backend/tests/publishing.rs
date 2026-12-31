//! What reaches GitHub, and what doesn't: forks, events at the same moment, and other people's comments.

mod world;

use axum::{body::Bytes, extract::State, http::HeaderMap, Json};
use merge_keeper::{db, pipeline::github_webhook};
use serde_json::{json, Value};
use world::{Hub, World, APP, BOT, REPO};

const MARKER: &str = "<!-- patchhive-mergekeeper-report -->";

fn clear(world: &mut World) {
    world.signals.clear();
    world.comments.clear();
}

/// GitHub's event for a finished check run, signed with `test-secret`.
async fn check_run_event(hub: &Hub, name: &str, signature: &str) -> Value {
    let body = format!(
        r#"{{"action":"completed","repository":{{"full_name":"acme/app"}},"check_run":{{"name":"{name}","pull_requests":[{{"number":7}}]}}}}"#
    );
    let mut headers = HeaderMap::new();
    headers.insert("x-github-event", "check_run".parse().unwrap());
    let signature = format!("sha256={signature}");
    headers.insert("x-hub-signature-256", signature.parse().unwrap());
    let answer = github_webhook(State(hub.app.clone()), headers, Bytes::from(body)).await;
    let Json(answer) = answer.unwrap();
    answer
}

/// One test, because the address of GitHub is read once per process.
#[tokio::test]
async fn reports_reach_the_right_place_once() {
    let hub = world::start("ghp_write").await;

    // A fork's commit is judged where the pull request is.
    hub.change(|world| world.pull["head"]["repo"]["full_name"] = "dev/app".into());
    let saved = hub.event("pull_request", "opened").await;
    assert!(saved.github_report.unwrap().delivered);
    hub.change(|world| {
        assert_eq!(world.signals.len(), 1);
        assert_eq!(world.signals[0].0, REPO);
        clear(world);
        world
            .comments
            .push(("mallory".into(), format!("{MARKER} hi")));
    });

    // Somebody else's comment with our marker is left alone and doesn't stop the report.
    hub.event("pull_request", "synchronize").await;
    hub.event("pull_request", "edited").await;
    hub.change(|world| {
        assert_eq!(world.trespasses, 0);
        assert_eq!(world.comments.len(), 2);
        assert_eq!(world.comments[0].1, format!("{MARKER} hi"));
        assert!(world.comments[1].0 == BOT && world.comments[1].1.contains("READY"));
        clear(world);
    });

    // Two events at the same moment leave one comment.
    tokio::join!(
        hub.event("pull_request", "opened"),
        hub.event("check_suite", "completed")
    );
    hub.change(|world| {
        assert_eq!(world.comments.len(), 1);
        clear(world);
    });

    // With an App token the verdict is a check run, and the same verdict is sent once.
    std::env::set_var("MERGE_KEEPER_GITHUB_TOKEN_RW", "ghs_app");
    hub.event("pull_request", "opened").await;
    let first = hub.published();
    assert_eq!(first.0, ["success"]);
    let saved = hub.event("check_suite", "completed").await;
    let message = saved.github_report.unwrap().message;
    assert!(message.contains("already shows"), "{message}");
    assert_eq!(hub.published(), first);

    // Its own check run starts nothing. Another one does.
    std::env::set_var("MERGE_KEEPER_GITHUB_WEBHOOK_SECRET", "test-secret");
    let runs = db::overview_counts().unwrap().runs;
    let own = "c96ddb675010090b36ef7387eaf88d2036b25d7c049a7a21f3e6069d24fca08f";
    let answer = check_run_event(&hub, "MergeKeeper", own).await;
    assert_eq!(answer["triggered"], false, "{answer}");
    assert_eq!(db::overview_counts().unwrap().runs, runs);
    let other = "f98f4763dcaeaa2e1a3e7cd81b539a648833e685fcdd94777587802e3ebf32d1";
    let answer = check_run_event(&hub, "build", other).await;
    assert_eq!(answer["triggered"], true, "{answer}");
    assert_eq!(hub.published(), first);

    // A press on "Re-run", a verdict that is gone from GitHub, and a new one are all sent.
    hub.event("check_run", "rerequested").await;
    assert_eq!(hub.published().0, ["success"; 2]);
    hub.change(clear);
    hub.event("check_suite", "completed").await;
    assert_eq!(hub.published().0, ["success"]);
    hub.change(|world| world.others = vec![json!({ "context": "ci", "state": "failure" })]);
    hub.event("check_suite", "completed").await;
    assert_eq!(hub.published().0, ["success", "failure"]);
    hub.change(|world| {
        assert!(world.comments.len() == 1 && world.comments[0].0 == APP);
        world.others[0]["state"] = "success".into();
    });

    // An event that was slower than a later one doesn't overwrite its verdict.
    let mut later = db::last_published(REPO, 7).unwrap();
    later.id = "later".into();
    later.created_at = "2999-01-01T00:00:00+00:00".into();
    db::save_assessment(&later).unwrap();
    let saved = hub.event("check_suite", "completed").await;
    assert!(saved.github_report.unwrap().message.contains("newer"));
    assert_eq!(hub.published().0, ["success", "failure"]);
}
