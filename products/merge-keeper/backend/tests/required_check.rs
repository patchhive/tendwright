//! MergeKeeper as a required check: GitHub says `blocked` until MergeKeeper itself has passed.

mod world;

use serde_json::{json, Value};
use world::{Hub, World};

type Change = Box<dyn FnOnce(&mut World)>;

/// What MergeKeeper says about the pull request after `change`, and why it holds it.
async fn verdict(hub: &Hub, change: impl FnOnce(&mut World)) -> (String, String) {
    hub.change(|world| {
        world.pull["mergeable_state"] = "blocked".into();
        world.protected = vec!["mergekeeper/readiness"];
        world.rules = json!([]);
        world.review_decision = Value::Null;
        world.waiting_owners = 0;
        world.refused = Vec::new();
        change(world);
    });
    let saved = hub.event("check_suite", "completed").await;
    let reasons = saved.warnings.iter();
    let reasons = reasons.map(|one| format!("{} {} {:?}", one.key, one.detail, one.evidence));
    (saved.readiness, reasons.collect::<Vec<_>>().join("\n"))
}

fn ruleset(checks: &[&str], reviews: Value) -> Value {
    let checks: Vec<_> = checks
        .iter()
        .map(|name| json!({ "context": name }))
        .collect();
    json!([
        { "type": "deletion" },
        { "type": "required_status_checks", "parameters": { "required_status_checks": checks } },
        { "type": "pull_request", "parameters": reviews },
    ])
}

/// One test, because the address of GitHub is read once per process.
#[tokio::test]
async fn only_what_others_still_owe_holds_a_blocked_pull_request() {
    let hub = world::start("ghp_write").await;
    let ready = ("ready".to_string(), String::new());
    let one = json!({ "required_approving_review_count": 1, "require_code_owner_review": true });
    let two = json!({ "required_approving_review_count": 2 });

    assert_eq!(verdict(&hub, |_| {}).await, ready);
    assert_eq!(hub.published().0, ["success"]);
    let app = verdict(&hub, |world| {
        world.protected.clear();
        world.rules = ruleset(&["MergeKeeper", "ci"], one.clone());
    });
    assert_eq!(app.await, ready);
    let enough = verdict(&hub, |world| {
        world.rules = ruleset(&[], two.clone());
        world.review_decision = "APPROVED".into();
    });
    assert_eq!(enough.await, ready);

    let held: [(&str, Change); 7] = [
        (
            "a required review",
            Box::new(|world| world.review_decision = "REVIEW_REQUIRED".into()),
        ),
        (
            "a required review",
            Box::new(|world| world.rules = ruleset(&[], two)),
        ),
        (
            "a required review",
            Box::new(|world| {
                world.rules = ruleset(&[], one);
                world.waiting_owners = 1;
            }),
        ),
        (
            "the required check `build`",
            Box::new(|world| world.protected.push("build")),
        ),
        (
            "Another branch-protection",
            Box::new(|world| world.protected = vec!["ci"]),
        ),
        (
            "could not read the rules",
            Box::new(|world| world.refused = vec!["GET /repos/acme/app/branches"]),
        ),
        (
            "could not read the rules",
            Box::new(|world| world.refused = vec!["GET /repos/acme/app/rules"]),
        ),
    ];
    for (reason, change) in held {
        let (readiness, reasons) = verdict(&hub, change).await;
        assert_eq!(readiness, "hold", "{reason}");
        assert!(reasons.contains(reason), "{reason}: {reasons}");
        let comment = hub.published().1.remove(0);
        assert!(comment.contains(reason), "{reason}: {comment}");
    }

    // A required check of somebody else that fails blocks, as it did.
    let failed = verdict(&hub, |world| {
        world.protected.push("ci");
        world.others[0]["state"] = "failure".into();
    });
    assert_eq!(failed.await.0, "blocked");
}
