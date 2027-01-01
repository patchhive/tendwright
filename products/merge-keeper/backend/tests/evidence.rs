//! What MergeKeeper could not read, or doesn't understand, never counts as good.

mod world;

use serde_json::{json, Value};
use world::{Hub, World};

type Change = Box<dyn FnOnce(&mut World)>;

const REVIEW_BEE: &str = "review-bee/review/github/pr";
const TRUST_GATE: &str = "trust-gate/review/github/pr";
const REPO_MEMORY: &str = "repo-memory/context";

fn run(status: &str, conclusion: Value) -> Value {
    json!({ "name": "build", "status": status, "conclusion": conclusion })
}

/// The verdict after `change`, the keys of its warnings and blockers, and the summary.
/// Before it, one check has passed and all three peers are content.
async fn verdict(hub: &Hub, change: impl FnOnce(&mut World)) -> (String, Vec<String>, String) {
    hub.change(|world| {
        world.others.clear();
        world.runs = vec![run("completed", "success".into())];
        world.peers = json!({
            REVIEW_BEE: { "status": "clear" },
            TRUST_GATE: { "recommendation": "safe" },
            REPO_MEMORY: { "repo": world::REPO, "summary": "", "entries": [], "prompt_lines": [] },
        });
        change(world);
    });
    let saved = hub.event("check_suite", "completed").await;
    let signals = saved.warnings.into_iter().chain(saved.blockers);
    let keys = signals.map(|one| one.key).collect();
    (saved.readiness, keys, saved.summary)
}

/// One test, because the address of GitHub is read once per process.
#[tokio::test]
async fn only_complete_evidence_makes_a_pull_request_ready() {
    let hub = world::start("ghp_write").await;
    let address = std::env::var("PATCHHIVE_TEST_GITHUB_API_URL").unwrap();
    for (name, peer) in [
        ("PATCHHIVE_REVIEW_BEE_URL", "review-bee"),
        ("PATCHHIVE_TRUST_GATE_URL", "trust-gate"),
        ("PATCHHIVE_REPO_MEMORY_URL", "repo-memory"),
    ] {
        std::env::set_var(name, format!("{address}/peers/{peer}"));
    }

    let (readiness, keys, summary) = verdict(&hub, |_| {}).await;
    assert_eq!((readiness.as_str(), keys.len()), ("ready", 0), "{keys:?}");
    assert!(summary.contains("1 check passed"), "{summary}");

    // Feedback that was resolved, or that nobody gave, is no reason of its own to wait.
    for status in ["resolved", "quiet"] {
        let (readiness, keys, _) = verdict(&hub, |world| {
            world.peers[REVIEW_BEE] = json!({ "status": status });
        })
        .await;
        assert_eq!((readiness.as_str(), keys.len()), ("ready", 0), "{keys:?}");
    }

    let cases: Vec<(&str, &str, Change)> = vec![
        ("no-checks", "hold", Box::new(|world| world.runs.clear())),
        (
            "checks-pending",
            "hold",
            Box::new(|world| world.runs.push(run("queued", Value::Null))),
        ),
        (
            "checks-unknown",
            "hold",
            Box::new(|world| world.runs.push(run("completed", "half_done".into()))),
        ),
        (
            "checks-unknown",
            "hold",
            Box::new(|world| world.runs.push(run("completed", Value::Null))),
        ),
        (
            "checks-unknown",
            "hold",
            Box::new(|world| world.others = vec![json!({ "context": "ci", "state": "odd" })]),
        ),
        (
            "checks-failing",
            "blocked",
            Box::new(|world| world.runs.push(run("completed", "failure".into()))),
        ),
        (
            // The one that fails is on GitHub's second page.
            "checks-failing",
            "blocked",
            Box::new(|world| {
                world.others = vec![json!({ "context": "ci", "state": "success" }); 100];
                world
                    .others
                    .push(json!({ "context": "last", "state": "failure" }));
            }),
        ),
        (
            "peer-verdict-unknown",
            "hold",
            Box::new(|world| world.peers[TRUST_GATE] = json!({ "recommendation": "perhaps" })),
        ),
        (
            "peer-verdict-unknown",
            "hold",
            Box::new(|world| world.peers[TRUST_GATE] = json!({})),
        ),
        (
            "peer-verdict-unknown",
            "hold",
            Box::new(|world| world.peers[REVIEW_BEE] = json!({})),
        ),
        (
            "trust-gate-block",
            "blocked",
            Box::new(|world| world.peers[TRUST_GATE] = json!({ "recommendation": "block" })),
        ),
    ];
    for (key, wanted, change) in cases {
        let (readiness, keys, summary) = verdict(&hub, change).await;
        assert_eq!((readiness.as_str(), keys), (wanted, vec![key.to_string()]));
        assert!(!summary.contains("merge-ready"), "{key}: {summary}");
    }

    for peer in [REVIEW_BEE, TRUST_GATE, REPO_MEMORY] {
        let gone = verdict(&hub, |world| {
            world.peers.as_object_mut().unwrap().remove(peer);
        });
        let (readiness, keys, _) = gone.await;
        assert_eq!(readiness, "hold", "{peer}");
        assert_eq!(keys, ["peer-unavailable"], "{peer}");
    }

    // A skipped check passes on GitHub, but it has tested nothing.
    let skipped = |world: &mut World| world.runs = vec![run("completed", "skipped".into())];
    let (readiness, _, summary) = verdict(&hub, skipped).await;
    assert_eq!(readiness, "ready");
    assert!(summary.contains("nothing here was tested"), "{summary}");

    // The owner of a repository without checks can say so.
    std::env::set_var("MERGE_KEEPER_REQUIRE_CHECKS", "false");
    let (readiness, _, summary) = verdict(&hub, |world| world.runs.clear()).await;
    assert_eq!(readiness, "ready");
    assert!(summary.contains("nothing here was tested"), "{summary}");

    // A pull request that nobody reviewed waits for an approval, and for nothing else. Where
    // none is required it is ready, and the summary says that nobody looked.
    let unreviewed = |world: &mut World| {
        world.reviews = json!([]);
        world.peers[REVIEW_BEE] = json!({ "status": "quiet" });
    };
    let (readiness, keys, _) = verdict(&hub, unreviewed).await;
    assert_eq!(
        (readiness.as_str(), keys),
        ("hold", vec!["no-approval".to_string()])
    );
    hub.change(|world| world.approval_required = false);
    let (readiness, keys, summary) = verdict(&hub, unreviewed).await;
    assert_eq!(readiness, "ready", "{keys:?}");
    assert!(summary.contains("nobody has reviewed it"), "{summary}");

    // A comment is a review too, though it decides nothing.
    let (readiness, _, summary) = verdict(&hub, |world| {
        world.reviews = json!([{ "id": 2, "state": "COMMENTED", "user": { "login": "ana" } }]);
    })
    .await;
    assert_eq!(readiness, "ready");
    assert!(!summary.contains("nobody"), "{summary}");
}
