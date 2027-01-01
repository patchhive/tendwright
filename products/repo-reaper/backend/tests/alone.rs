//! RepoReaper without a TrustGate: it reviews by itself, and spends nothing when it can't publish.

mod world;

use axum::{
    body::Body,
    http::{Method, Request},
    Router,
};
use hmac::{Hmac, KeyInit, Mac};
use patchhive_trust_gate_engine::{models::RepoRuleSet, store};
use repo_reaper::{db, pr_limit, routes};
use serde_json::{json, Value};
use std::sync::LazyLock;
use tower::ServiceExt;
use world::*;

/// The webhook secret, new for each run.
static SECRET: LazyLock<String> = LazyLock::new(|| uuid::Uuid::new_v4().to_string());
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
            until(|| !night.state.active_run.is_active()).await;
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
    std::env::set_var("WEBHOOK_SECRET", SECRET.as_str());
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

    without_the_list_only_an_administrators_repository_is_written_to(&night).await;
    nothing_is_spent_when_nothing_can_be_published(&night).await;
    a_reviewed_draft_is_opened(&night).await;
    a_person_stops_a_webhook_run(&night).await;
    a_bad_review_stops_the_pull_request(&night).await;
    no_patch_is_paid_for_once_the_review_stops(&night).await;
    a_follow_up_keeps_to_its_limit(&night).await;
    an_owner_gets_a_limited_number_of_pull_requests(&night).await;
    std::fs::remove_dir_all(night.folder).unwrap();
}

/// The world has the public opt-out list switched off. An allowlist does not replace it.
async fn without_the_list_only_an_administrators_repository_is_written_to(night: &Night) {
    let allow = |list: &str| {
        let conn = db::get_conn().unwrap();
        patchhive_product_core::repo_policy::record_listing(&conn, REPO, list, "test").unwrap();
    };
    allow("allowlist");
    night.world().foreign = REPO;
    let [asked, comments, forks, pulls] = traces(night);
    for entry in ENTRIES {
        begin(night, entry).await;
        let world = night.world();
        let shown = [world.comments.len(), world.forks, world.pulls.len()];
        assert_eq!(shown, [comments, forks, pulls], "{entry} wrote to GitHub");
        assert_eq!(
            world.patches_asked("fixable"),
            0,
            "{entry} paid for a patch"
        );
    }
    // Scouts score issues before a repository is chosen. Nothing after that is paid for.
    assert!(night.world().asked[asked..]
        .iter()
        .all(|(role, _)| *role == "scout"));
    let refusal = db::github_write_refusal(&night.state.http, REPO).await;
    assert!(refusal.unwrap().contains("does not administer acme/alone"));
    night.world().foreign = "";
    let conn = db::get_conn().unwrap();
    patchhive_product_core::repo_policy::remove_listings(&conn, REPO).unwrap();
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

async fn a_person_stops_a_webhook_run(night: &Night) {
    forget_pushed_branches(night);
    let asked = night.world().patches_asked("fixable");
    night.world().pause = Some(("reaper", asked + 1));
    let stop = async {
        until(|| night.world().patches_asked("fixable") > asked).await;
        let active = night.state.active_run.describe();
        assert_eq!(
            night
                .state
                .active_run
                .stop(active["run_id"].as_str().unwrap()),
            Some(true)
        );
        night.world().pause = None;
        until(|| !night.state.active_run.is_active()).await;
        active["run_id"].as_str().unwrap().to_string()
    };
    let state = &night.state;
    // `begin` waits for a pull request or a refusal, and there will be neither.
    let run_id = tokio::select! {
        _ = begin(night, "webhook") => panic!("a stopped run opened a pull request"),
        run_id = stop => run_id,
    };
    assert!(!state.active_run.is_active() && night.world().pulls.is_empty());
    let conn = db::get_conn().unwrap();
    let sql = "SELECT status FROM repo_reaper_runs WHERE id=?1";
    let status: String = conn.query_row(sql, [run_id], |row| row.get(0)).unwrap();
    assert_eq!(status, "cancelled");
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
    night.world().memory_dies_after = "reaper";
    held("repo_memory_unavailable").await;
}

/// RepoMemory answered when the run began, and stops before a patch is asked for.
async fn no_patch_is_paid_for_once_the_review_stops(night: &Night) {
    for (after, may_ask) in [("scout", 0), ("judge", 1)] {
        night.world().memory = "";
        night.world().memory_dies_after = after;
        forget_pushed_branches(night);
        let asked = night.world().asked.len();
        let shown = night.press_run("direct", REPO).await;
        let world = night.world();
        let roles: Vec<_> = world.asked[asked..].iter().map(|(role, _)| *role).collect();
        let judges = roles.iter().filter(|role| **role == "judge").count();
        assert_eq!(judges, may_ask, "after the {after}: {roles:?}");
        assert!(!roles.contains(&"reaper"), "after the {after}: {roles:?}");
        assert!(world.pulls.is_empty());
        assert!(shown.contains("review_unavailable"), "{shown}");
    }
    night.world().memory = "";
    night.world().memory_dies_after = "";
}

async fn a_follow_up_keeps_to_its_limit(night: &Night) {
    let branch = std::process::Command::new("git")
        .args(["branch", "reaper/follow-up", "main"])
        .current_dir(night.folder.join("app"))
        .status();
    assert!(branch.unwrap().success());
    night.world().pull_state = "open";
    let ask = async |limit: f64| {
        let request = json!({
            "repository": REPO, "pull_request_number": 99, "pull_request_title": "fixable",
            "maintainer_message": "Please change it", "maintainer_login": "maintainer",
            "cost_budget_usd": limit,
        });
        let asked = night.world().asked.len();
        let path = "/maintainer-engagements/follow-up";
        let answer: Value = serde_json::from_str(&post(night, path, &[], request).await).unwrap();
        let asked = night.world().asked.len() - asked;
        (asked, answer["cost"].as_f64().unwrap())
    };
    let (asked, cost) = ask(0.000001).await;
    assert_eq!(
        (asked, cost),
        (0, 0.0),
        "the limit holds before the first call"
    );
    let (asked, cost) = ask(5.0).await;
    assert!(
        asked > 0 && cost > 0.0 && cost < 5.0,
        "{asked} calls, {cost}"
    );

    night.world().pull_state = "";

    std::env::set_var("COST_BUDGET_USD", "0.000001");
    let before = night.world().asked.len();
    night.press_dry_run(REPO).await;
    night.press_run("direct", REPO).await;
    assert_eq!(night.world().asked.len(), before, "a run with no room");
    std::env::set_var("COST_BUDGET_USD", "5");
    night.press_dry_run(REPO).await;
    assert!(night.world().asked.len() > before);

    std::env::set_var("COST_BUDGET_USD", "5 USD");
    let before = traces(night);
    for entry in ENTRIES {
        begin(night, entry).await;
        assert_eq!(
            traces(night),
            before,
            "{entry} with a cap that can't be read"
        );
    }
    std::env::remove_var("COST_BUDGET_USD");
}

async fn an_owner_gets_a_limited_number_of_pull_requests(night: &Night) {
    night.world().memory = "";
    night.world().memory_dies_after = "";
    std::env::set_var("REAPER_MAX_OPEN_PRS_PER_OWNER", "1");
    let conn = db::get_conn().unwrap();
    conn.execute("DELETE FROM repo_reaper_pr_tracking", [])
        .unwrap();
    drop(conn);
    db::track_pr(7, "Acme/Other", "earlier").unwrap();

    // GitHub says it is open, or does not say. Neither makes room.
    let before = traces(night);
    for state in ["open", ""] {
        night.world().pull_state = state;
        for entry in ["button", "schedule", "webhook"] {
            let shown = begin(night, entry).await;
            assert_eq!(traces(night), before, "{entry}, `{state}`");
            if entry != "schedule" {
                assert!(shown.contains("the limit is 1"), "{entry}: {shown}");
            }
        }
    }

    night.world().pull_state = "closed";
    forget_pushed_branches(night);
    night.press_run("direct", REPO).await;
    assert_eq!(std::mem::take(&mut night.world().pulls).len(), 1);

    night.world().pull_state = "open";
    // Two issues at once: the second waits for the first, and then there is no room.
    forget_pushed_branches(night);
    let before = night.world().patches_asked("fixable");
    night.press_run("direct", "duo/pair").await;
    assert_eq!(night.world().pulls.len(), 1);
    assert_eq!(night.world().patches_asked("fixable"), before + 1);

    let refused = |claim: Result<_, String>| claim.err().unwrap_or_default();
    let claim = refused(pr_limit::claim(&night.state.http, "duo/x").await);
    assert!(claim.contains("the limit is 1"), "{claim}");
    std::env::set_var("REAPER_MAX_OPEN_PRS_PER_OWNER", "many");
    let claim = refused(pr_limit::claim(&night.state.http, "new/x").await);
    assert!(claim.contains("whole number"), "{claim}");
    // HiveCore counts for the whole suite, so it decides.
    std::env::set_var("PATCHHIVE_HIVECORE_URL", &night.address);
    assert!(pr_limit::claim(&night.state.http, "duo/x").await.is_ok());
    std::env::remove_var("PATCHHIVE_HIVECORE_URL");
}
