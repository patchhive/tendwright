//! RepoReaper without a TrustGate: it reviews by itself, and spends nothing when it can't publish.

mod world;

use axum::{
    body::Body,
    http::{Method, Request},
    Router,
};
use hmac::{Hmac, KeyInit, Mac};
use patchhive_trust_gate_engine::{models::RepoRuleSet, store};
use repo_reaper::{db, routes};
use serde_json::{json, Value};
use tower::ServiceExt;
use world::*;

const SECRET: &str = "webhook-secret";
const REPO: &str = "acme/alone";

/// Every way to start work that can end in a pull request or a commit.
const ENTRIES: [&str; 4] = ["button", "schedule", "webhook", "follow-up"];

/// What was spent or shown in public so far: AI calls, comments, forks and pull requests.
fn traces(night: &Night) -> [usize; 4] {
    let world = night.world();
    [
        world.asked.len(),
        world.comments.len(),
        world.forks,
        world.pulls.len(),
    ]
}

async fn post(night: &Night, path: &str, headers: &[(&str, String)], body: Value) -> String {
    let app = Router::new()
        .merge(routes::webhook::router())
        .merge(routes::engagement::router())
        .merge(routes::review_rules::router())
        .with_state(night.state.clone());
    let request = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header("content-type", "application/json");
    let request = headers.iter().fold(request, |request, (name, value)| {
        request.header(*name, value)
    });
    let answer = app.oneshot(request.body(Body::from(body.to_string())).unwrap());
    let answer = answer.await.unwrap().into_body();
    let answer = axum::body::to_bytes(answer, usize::MAX).await.unwrap();
    String::from_utf8(answer.to_vec()).unwrap()
}

/// Start work one way, wait for its end, and return what the caller gets to see.
async fn begin(night: &Night, entry: &str) -> String {
    match entry {
        "button" => night.press_run("direct", REPO).await,
        "schedule" => {
            post(
                night,
                "/automation/run/schedules/nightly/run",
                &[],
                json!({}),
            )
            .await
        }
        "webhook" => {
            let issue = json!({
                "action": "opened", "repository": { "full_name": REPO },
                "issue": { "id": 1, "number": 1, "title": "fixable", "body": "It breaks", "labels": [{ "name": "bug" }] },
            });
            let mut signature = Hmac::<sha2::Sha256>::new_from_slice(SECRET.as_bytes()).unwrap();
            signature.update(issue.to_string().as_bytes());
            let signature = signature.finalize().into_bytes();
            let signature: String = signature.iter().map(|byte| format!("{byte:02x}")).collect();
            let headers = [
                ("X-GitHub-Event", "issues".to_string()),
                ("X-Hub-Signature-256", format!("sha256={signature}")),
            ];
            let before = LOG.lock().unwrap().len();
            let answer = post(night, "/webhook/github", &headers, issue).await;
            assert!(answer.contains("\"triggered\":true"), "{answer}");
            // GitHub has its answer already, so only the log says how it went.
            until(|| {
                let held = String::from_utf8_lossy(&LOG.lock().unwrap()[before..])
                    .contains("webhook issue held");
                held || !night.world().pulls.is_empty()
            })
            .await;
            until(|| {
                !night
                    .state
                    .run_active
                    .load(std::sync::atomic::Ordering::SeqCst)
            })
            .await;
            String::from_utf8_lossy(&LOG.lock().unwrap()[before..]).into_owned()
        }
        _ => {
            let request = json!({
                "repository": REPO, "pull_request_number": 99, "pull_request_title": "fixable",
                "maintainer_message": "Please change it", "maintainer_login": "maintainer",
            });
            post(night, "/maintainer-engagements/follow-up", &[], request).await
        }
    }
}

fn reviews() -> Vec<Value> {
    let conn = db::get_conn().unwrap();
    let mut rows = conn
        .prepare("SELECT review_json FROM reviews ORDER BY created_at")
        .unwrap();
    let rows = rows.query_map([], |row| row.get::<_, String>(0)).unwrap();
    rows.map(|review| serde_json::from_str(&review.unwrap()).unwrap())
        .collect()
}

/// One test, because the settings are read once per process.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn alone() {
    let night = start(false).await;
    std::env::set_var("WEBHOOK_SECRET", SECRET);
    std::env::set_var(
        "PATCHHIVE_REPO_MEMORY_URL",
        format!("{}/memory", night.address),
    );
    night
        .state
        .watch_mode
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let schedule = json!({
        "name": "nightly", "cadence_hours": 24, "enabled": true, "target_selection_mode": "direct",
        "payload": request("direct", REPO),
    });
    let saved = post(&night, "/automation/run/schedules", &[], schedule).await;
    assert!(saved.contains("nightly"), "{saved}");
    // Our own pull request, which a maintainer comments on.
    db::track_pr(99, REPO, "earlier").unwrap();

    nothing_is_spent_when_nothing_can_be_published(&night).await;
    a_reviewed_draft_is_opened(&night).await;
    a_bad_review_stops_the_pull_request(&night).await;
    std::fs::remove_dir_all(night.folder).unwrap();
}

async fn nothing_is_spent_when_nothing_can_be_published(night: &Night) {
    let before = traces(night);
    let refused = async |why: &str| {
        for entry in ENTRIES {
            let shown = begin(night, entry).await;
            assert!(shown.contains(why), "{entry} should say `{why}`: {shown}");
            assert_eq!(traces(night), before, "{entry}, {why}");
        }
    };

    night.world().memory = "down";
    refused("RepoMemory context request failed").await;
    night.world().memory = "";

    // A TrustGate that is set decides, so one that is down stops everything.
    std::env::set_var(
        "PATCHHIVE_TRUST_GATE_URL",
        format!("{}/gate", night.address),
    );
    night.world().gate_down = true;
    refused("TrustGate review returned HTTP 503").await;
    std::env::remove_var("PATCHHIVE_TRUST_GATE_URL");

    let sql = "INSERT INTO rule_sets VALUES('acme/other', 'not json', '', '')";
    db::get_conn().unwrap().execute(sql, []).unwrap();
    refused("could not read the saved rules").await;
    db::get_conn()
        .unwrap()
        .execute("DELETE FROM rule_sets", [])
        .unwrap();

    for (name, why) in [
        ("BOT_GITHUB_EMAIL", "BOT_GITHUB_EMAIL is not set"),
        (
            "REPO_REAPER_GITHUB_TOKEN_RW",
            "no GitHub token that can write",
        ),
    ] {
        let value = std::env::var(name).unwrap();
        std::env::remove_var(name);
        refused(why).await;
        std::env::set_var(name, value);
    }
    let smith = night.state.agents.write().await.remove("smith").unwrap();
    for entry in ENTRIES {
        let shown = begin(night, entry).await.to_lowercase();
        assert!(shown.contains("no smith agent"), "{entry}: {shown}");
        assert_eq!(traces(night), before, "{entry} without a smith");
    }
    night
        .state
        .agents
        .write()
        .await
        .insert("smith".into(), smith);
    let follow_ups = db::tracked_pull_request(REPO, 99).await.unwrap().unwrap();
    assert_eq!(follow_ups.follow_up_count, 0, "a refusal is no attempt");
    assert!(reviews().is_empty(), "a check leaves no review behind");
}

/// The fork keeps the branch of an earlier pull request for the same issue.
fn forget_pushed_branches(night: &Night) {
    let script = "git for-each-ref --format='delete %(refname)' refs/heads | grep -v main | git update-ref --stdin";
    let app = night.folder.join("app");
    let done = std::process::Command::new("sh")
        .args(["-c", script])
        .current_dir(app)
        .status();
    assert!(done.unwrap().success());
}

async fn a_reviewed_draft_is_opened(night: &Night) {
    for entry in ["button", "schedule", "webhook"] {
        forget_pushed_branches(night);
        let shown = begin(night, entry).await;
        let pulls = std::mem::take(&mut night.world().pulls);
        assert_eq!(pulls.len(), 1, "{entry}: {shown}");
        assert_eq!(pulls[0]["draft"], true, "its tests did not run");
        let review = reviews().pop().expect("a saved review");
        assert_eq!(review["recommendation"], "safe");
        assert_eq!(review["engine_version"], "0.1.0");
        assert!(review["diff"].as_str().unwrap().contains("+fixable"));
        assert_eq!(review["rules"]["repo"], REPO);
    }
    assert_eq!(reviews().len(), 3);
}

async fn a_bad_review_stops_the_pull_request(night: &Night) {
    let held = async |why: &str| {
        forget_pushed_branches(night);
        let [asked, _, forks, _] = traces(night);
        night.press_run("direct", REPO).await;
        let world = night.world();
        assert!(world.asked.len() > asked && world.forks > forks, "{why}");
        assert!(world.pulls.is_empty(), "{why}");
        let reviews = reviews();
        let findings = reviews.last().unwrap()["findings"].to_string();
        assert!(findings.contains(why), "{why}: {findings}");
    };

    // Saved under another spelling, the way a person may type it.
    let rules = RepoRuleSet {
        repo: "Acme/Alone".into(),
        blocked_paths: vec!["app.txt".into()],
        ..RepoRuleSet::default()
    };
    let saved = post(night, "/review-rules", &[], json!(rules)).await;
    assert!(saved.contains(REPO), "{saved}");
    held("blocked_paths").await;
    store::delete_rules(&db::get_conn().unwrap(), REPO).unwrap();

    night.world().memory = "lesson";
    held("failguard_policy").await;

    night.world().memory = "";
    night.world().memory_dies = true;
    held("repo_memory_unavailable").await;
}
