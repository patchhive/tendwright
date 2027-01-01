//! HiveCore orders an emergency stop while RepoReaper is at work.

mod world;

use axum::{extract::State, Json};
use patchhive_product_core::emergency_stop::{
    refusal, OperationState, StopAnswer, StopOrder, StopState,
};
use repo_reaper::{
    active_run,
    db::{self, RunStart},
    fix_worker::{run_follow_up, FollowUpRequest},
};
use world::*;

fn order(state: StopState, revision: i64) -> StopOrder {
    StopOrder {
        id: "stop".into(),
        state,
        reason: "A leaked token".into(),
        engaged_at: chrono::Utc::now().to_rfc3339(),
        revision,
    }
}

async fn send(night: &Night, order: StopOrder) -> StopAnswer {
    let answer = active_run::emergency_stop(State(night.state.clone()), Json(order)).await;
    answer.expect("RepoReaper obeys").0
}

fn forget(night: &Night) {
    forget_pushed_branches(night);
    let mut world = night.world();
    world.asked.clear();
    world.pulls.clear();
    world.comments.clear();
    world.deleted.clear();
}

/// One test, because the order holds for the whole process.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_emergency_stop() {
    let night = start(true).await;

    // A hunt that is writing a patch stops, and publishes nothing.
    night.world().pause = Some(("reaper", 1));
    let engaged = order(StopState::On, 1);
    let hunt = night.press_run("direct", "duo/pair");
    let stop = async {
        until(|| night.world().asked.iter().any(|(who, _)| *who == "reaper")).await;
        let comments = night.world().comments.len();
        let answer = send(&night, engaged.clone()).await;
        let [hunt] = &answer.operations[..] else {
            panic!("one hunt: {answer:?}");
        };
        assert_eq!(hunt.state, OperationState::Stopping);
        assert_eq!(
            (&*hunt.kind, hunt.repository.as_deref()),
            ("hunt", Some("duo/pair"))
        );
        night.world().pause = None;
        (hunt.run_id.clone(), comments)
    };
    let (shown, (run_id, comments)) = tokio::join!(hunt, stop);
    assert!(shown.contains("\"status\":\"cancelled\""), "{shown}");
    {
        let world = night.world();
        assert!(world.pulls.is_empty());
        assert_eq!(world.comments.len(), comments, "no new comment");
        for issue in ["duo/pair#1", "duo/pair#2"] {
            for comment in world.by_bot(issue) {
                assert!(comment.contains("was cancelled"), "{issue}: {comment}");
            }
        }
    }
    // HiveCore keeps asking. The same order is the same stop, and now the hunt is over.
    let answer = send(&night, engaged.clone()).await;
    assert_eq!(answer.operations.len(), 1);
    assert_eq!(answer.operations[0].run_id, run_id);
    assert_eq!(answer.operations[0].state, OperationState::Cancelled);

    // Nothing starts, whoever asks, and the AI is not asked either.
    let asked = night.world().asked.len();
    let shown = night.press_run("direct", "duo/pair").await;
    assert!(shown.contains("The emergency stop is on"), "{shown}");
    let follow_up = |repo: &str| FollowUpRequest {
        repo: repo.into(),
        pr_number: 1,
        issue_title: "x".into(),
        comment_body: "x".into(),
        comment_author: "owner".into(),
        cost_budget_usd: 0.0,
    };
    let (refused, cost) = run_follow_up(night.state.clone(), follow_up("duo/pair")).await;
    assert_eq!(refused.unwrap_err().reason(), "emergency_stop");
    assert_eq!(cost, 0.0);
    assert_eq!(night.world().asked.len(), asked);
    assert!(night.world().pulls.is_empty());

    // After the end, the next hunt is a normal one.
    let answer = send(&night, order(StopState::Off, 2)).await;
    assert!(answer.operations.is_empty() && refusal().is_none());
    forget(&night);
    let shown = night.press_run("direct", "duo/pair").await;
    assert!(shown.contains("\"status\":\"done\""), "{shown}");
    assert_eq!(night.world().pulls.len(), 2);

    // A stop between the push and the pull request: the branch goes away again.
    forget(&night);
    night.world().stop_after_push = Some(order(StopState::On, 3));
    let shown = night.press_run("direct", "acme/alone").await;
    assert!(shown.contains("The emergency stop is on"), "{shown}");
    {
        let world = night.world();
        assert!(world.stop_after_push.is_none(), "it came");
        assert!(world.pulls.is_empty());
        assert_eq!(world.deleted, ["reaper/issue-1"]);
    }

    // A run that ended before the stop is not one of its operations.
    send(&night, order(StopState::Off, 4)).await;
    let answer = send(&night, order(StopState::On, 5)).await;
    assert_eq!(answer.operations, []);
    // One that is at work without the page's own place in line is.
    let start = RunStart {
        run_id: "follow",
        config_json: r#"{"kind":"pr_follow_up","repo":"duo/pair"}"#,
        dry_run: false,
        operation_id: None,
    };
    db::start_run(start).unwrap();
    let answer = send(&night, order(StopState::On, 5)).await;
    assert_eq!(answer.operations[0].kind, "follow_up");
    assert_eq!(answer.operations[0].state, OperationState::Stopping);
    std::fs::remove_dir_all(night.folder).unwrap();
}
