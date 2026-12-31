//! What happens to a published verdict when the pull request is merged, closed and reopened.

mod world;

#[tokio::test]
async fn a_closed_pull_request_keeps_its_last_verdict() {
    let hub = world::start("ghp_write").await;
    assert_eq!(hub.event("pull_request", "opened").await.readiness, "ready");
    let published = hub.published();
    assert_eq!(published.0, ["success"]);
    assert_eq!(published.1.len(), 1);

    for merged in [true, false] {
        hub.change(|world| {
            world.pull["state"] = "closed".into();
            world.pull["merged"] = merged.into();
        });
        for (event, action) in [
            ("pull_request", "closed"),
            ("check_run", "completed"),
            ("pull_request_review", "submitted"),
        ] {
            let saved = hub.event(event, action).await;
            assert_eq!(saved.readiness, "blocked");
            assert_eq!(
                hub.published(),
                published,
                "{event} {action}, merged: {merged}"
            );
            let report = saved.github_report.unwrap();
            assert!(!report.attempted && report.message.contains("no longer open"));
        }
    }
    assert_eq!(merge_keeper::db::overview_counts().unwrap().runs, 7);

    hub.change(|world| {
        world.pull["state"] = "open".into();
        world.others[0]["state"] = "failure".into();
    });
    hub.event("pull_request", "reopened").await;
    let (states, comments) = hub.published();
    assert_eq!(states, ["success", "failure"]);
    assert!(comments.len() == 1 && comments[0].contains("MergeKeeper: BLOCKED"));
}
