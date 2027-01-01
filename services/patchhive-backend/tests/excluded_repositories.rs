#![cfg(feature = "suite")]
//! No route of any product may touch a repository that said no (#188).

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    body::Body,
    extract::State,
    http::{Request, Uri},
    Json, Router,
};
use patchhive_product_core::repo_policy;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const KEY: &str = "excluded-repositories";
const DENIED: &str = "acme/denied";
const OPEN: &str = "acme/open";

/// Every route that is given a repository and goes there, with what to send.
///
/// Each is called for a denied repository and for an open one. GitHub and the AI must hear only
/// of the open one, so a route that does nothing at all fails too.
fn routes(repo: &str) -> Vec<(&'static str, Option<&'static str>, Value)> {
    let pull = json!({ "repo": repo, "pr_number": 7 });
    let opened = json!({
        "action": "opened", "repository": { "full_name": repo },
        "pull_request": { "number": 7, "title": "x", "head": { "sha": "a", "ref": "b" } },
    });
    let bug = json!({
        "action": "opened", "repository": { "full_name": repo },
        "issue": { "id": 1, "number": 1, "title": format!("A bug in {repo}"), "body": "", "labels": [{ "name": "bug" }] },
    });
    let hunt = json!({
        "target_repo": repo, "target_selection_mode": "direct", "max_issues": 1, "retry_count": 0,
    });
    let scan = json!({
        "search_query": format!("repo:{repo}"), "topics": [], "languages": [], "min_stars": 0,
        "max_repos": 1, "issues_per_repo": 1, "stale_days": 30,
    });
    let follow_up = json!({
        "repository": repo, "pull_request_number": 7, "pull_request_title": "x",
        "maintainer_message": "Please rename it", "maintainer_login": "owner",
    });
    let reply = json!({
        "repository": repo, "artifact_kind": "pull_request", "number": 7, "body": "Thanks",
    });
    vec![
        (
            "dep-triage/scan/github/dependencies",
            None,
            json!({ "repo": repo }),
        ),
        (
            "flake-sting/scan/github/actions",
            None,
            json!({ "repo": repo }),
        ),
        ("merge-keeper/assess/github/pr", None, pull.clone()),
        (
            "merge-keeper/webhooks/github",
            Some("pull_request"),
            opened.clone(),
        ),
        (
            "refactor-scout/scan/local",
            None,
            json!({ "repo_path": repo }),
        ),
        (
            "release-sentry/check/github/release",
            None,
            json!({ "repo": repo }),
        ),
        (
            "repo-memory/ingest",
            None,
            json!({ "repo": repo, "merged_pr_limit": 1, "issue_limit": 1, "since_days": 1 }),
        ),
        ("repo-reaper/dry-run", None, hunt.clone()),
        ("repo-reaper/run", None, hunt),
        (
            "repo-reaper/maintainer-engagements/follow-up",
            None,
            follow_up,
        ),
        ("repo-reaper/maintainer-engagements/reply", None, reply),
        ("repo-reaper/webhook/github", Some("issues"), bug),
        ("review-bee/review/github/pr", None, pull.clone()),
        (
            "review-bee/webhooks/github",
            Some("pull_request"),
            opened.clone(),
        ),
        ("signal-hive/scan", None, scan),
        ("trust-gate/review/github/pr", None, pull),
        ("trust-gate/webhooks/github", Some("pull_request"), opened),
        (
            "vuln-triage/scan/github/findings",
            None,
            json!({ "repo": repo }),
        ),
    ]
}

/// The other routes that change something. None goes to a repository named in the request.
const STAY_HERE: &str = "
    refactor-scout/presets* refactor-scout/schedules* refactor-scout/repo-lists*
    signal-hive/presets* signal-hive/schedules* signal-hive/repo-lists* signal-hive/smoke
    repo-reaper/presets* repo-reaper/schedules* repo-reaper/repo-lists* repo-reaper/automation/*
    repo-reaper/config repo-reaper/models/* repo-reaper/agents* repo-reaper/cooldowns/*
    repo-reaper/watch-mode repo-reaper/runs/* repo-reaper/review-rules*
    trust-gate/rules* trust-gate/templates*

    repo-reaper/emergency-stop trust-gate/emergency-stop merge-keeper/emergency-stop
    review-bee/emergency-stop

    repo-memory/memories/* repo-memory/failguard/* repo-memory/context
    trust-gate/review trust-gate/reviews/changes repo-reaper/pr-tracking/*

    hive-core/*
";
// The first block is settings. A saved schedule runs the code of the routes above. The second
// works on text in the request, on what is saved here, or on pull requests that RepoReaper
// opened. HiveCore hands work to the other products, which refuse it.

fn stays_here(path: &str) -> bool {
    STAY_HERE
        .split_whitespace()
        .any(|known| match known.strip_suffix('*') {
            Some(start) => path.starts_with(start),
            None => path == known,
        })
}

type Asked = Arc<Mutex<Vec<String>>>;

/// GitHub and the AI. Both only write down what they are asked.
async fn outside(State(asked): State<Asked>, uri: Uri, body: String) -> Json<Value> {
    asked
        .lock()
        .unwrap()
        .push(format!("{uri} {body}").replace("%2F", "/"));
    Json(json!({ "login": "bot", "permissions": { "admin": true } }))
}

fn suite() -> Router {
    [
        ("dep-triage", dep_triage::router()),
        ("flake-sting", flake_sting::router()),
        ("hive-core", hive_core::router()),
        ("merge-keeper", merge_keeper::router()),
        ("refactor-scout", refactor_scout::router()),
        ("release-sentry", release_sentry::router()),
        ("repo-memory", repo_memory::router()),
        ("repo-reaper", repo_reaper::router()),
        ("review-bee", review_bee::router()),
        ("signal-hive", signal_hive::router()),
        ("trust-gate", trust_gate::router()),
        ("vuln-triage", vuln_triage::router()),
    ]
    .into_iter()
    .fold(Router::new(), |all, (name, product)| {
        all.nest(&format!("/{name}"), product)
    })
}

fn signature(body: &str) -> String {
    let mut block = [0u8; 64];
    block[..KEY.len()].copy_from_slice(KEY.as_bytes());
    let pad = |with: u8| block.map(|byte| byte ^ with);
    let inner = Sha256::new()
        .chain_update(pad(0x36))
        .chain_update(body)
        .finalize();
    hex(&Sha256::new()
        .chain_update(pad(0x5c))
        .chain_update(inner)
        .finalize())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What a route answers. A run answers until it is over.
async fn call(suite: &Router, path: &str, event: Option<&str>, body: &Value) -> String {
    let body = body.to_string();
    let mut request = Request::post(format!("/{path}"))
        .header("X-API-Key", KEY)
        .header("Content-Type", "application/json");
    if let Some(event) = event {
        request = request
            .header("X-GitHub-Event", event)
            .header(
                "X-GitHub-Delivery",
                format!("{path} {}", hex(&Sha256::digest(&body))),
            )
            .header(
                "X-Hub-Signature-256",
                format!("sha256={}", signature(&body)),
            );
    }
    let answer = suite
        .clone()
        .oneshot(request.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = answer.status();
    let body = axum::body::to_bytes(answer.into_body(), usize::MAX)
        .await
        .unwrap();
    format!("{status} {}", String::from_utf8_lossy(&body))
}

fn sql(statement: &str) {
    let path = std::env::var("PATCHHIVE_DB_PATH").unwrap();
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch(statement)
        .unwrap();
}

async fn start(asked: &Asked) -> Router {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(outside).with_state(asked.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let folder = std::env::temp_dir().join(format!("excluded-{}", uuid()));
    std::fs::create_dir_all(&folder).unwrap();
    let hash = hex(&Sha256::digest(KEY));
    for product in [
        "DEP_TRIAGE",
        "FLAKE_STING",
        "HIVE_CORE",
        "MERGE_KEEPER",
        "REFACTOR_SCOUT",
        "RELEASE_SENTRY",
        "REPO_MEMORY",
        "REAPER",
        "REVIEW_BEE",
        "SIGNAL",
        "TRUST",
        "VULN_TRIAGE",
    ] {
        std::env::set_var(format!("{product}_API_KEY_HASH"), &hash);
        std::env::remove_var(format!("{product}_DB_PATH"));
    }
    for name in ["HTTPS_PROXY", "https_proxy", "NO_PROXY", "no_proxy"] {
        std::env::remove_var(name);
    }
    for (name, value) in [
        (
            "PATCHHIVE_DB_PATH",
            folder.join("suite.db").to_str().unwrap(),
        ),
        ("PATCHHIVE_TEST_GITHUB_API_URL", "http://github.test"),
        // The products ask for github.test, and this is how they get there.
        ("HTTP_PROXY", &address),
        ("http_proxy", &address),
        // So does git, which would go to the real GitHub.
        ("GIT_CONFIG_COUNT", "1"),
        (
            "GIT_CONFIG_KEY_0",
            "url.http://github.test/repos/.insteadOf",
        ),
        ("GIT_CONFIG_VALUE_0", "https://github.com/"),
        ("GIT_ALLOW_PROTOCOL", "http"),
        ("REFACTOR_SCOUT_ALLOW_REMOTE_FS", "true"),
        ("PATCHHIVE_OPT_OUT_LIST", "off"),
        ("PATCHHIVE_GITHUB_TOKEN_RO", KEY),
        ("REPO_REAPER_GITHUB_TOKEN_RW", KEY),
        ("BOT_GITHUB_USER", "bot"),
        ("BOT_GITHUB_EMAIL", "bot@example.com"),
        ("PROVIDER_API_KEY", KEY),
        ("OPENAI_BASE_URL", "http://ai.test/v1"),
        ("WEBHOOK_SECRET", KEY),
        ("HIVE_CORE_GITHUB_WEBHOOK_SECRET", KEY),
        ("MERGE_KEEPER_GITHUB_WEBHOOK_SECRET", KEY),
        ("REVIEW_BEE_GITHUB_WEBHOOK_SECRET", KEY),
        ("TRUST_GITHUB_WEBHOOK_SECRET", KEY),
        ("REAPER_WORK_DIR", folder.join("work").to_str().unwrap()),
    ] {
        std::env::set_var(name, value);
    }
    dep_triage::db::init_db().unwrap();
    flake_sting::db::init_db().unwrap();
    hive_core::db::init_db().unwrap();
    merge_keeper::db::init_db().unwrap();
    refactor_scout::db::init_db().unwrap();
    release_sentry::db::init_db().unwrap();
    repo_memory::db::init_db().unwrap();
    repo_reaper::db::init_db().unwrap();
    review_bee::db::init_db().unwrap();
    signal_hive::db::init_db().unwrap();
    trust_gate::db::init_db().unwrap();
    vuln_triage::db::init_db().unwrap();
    suite()
}

fn uuid() -> String {
    format!("{}-{:?}", std::process::id(), std::time::Instant::now())
        .replace([' ', '{', '}', ':'], "")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_repository_that_said_no_is_left_alone() {
    let asked = Asked::default();
    let suite = start(&asked).await;
    let conn = rusqlite::Connection::open(std::env::var("PATCHHIVE_DB_PATH").unwrap()).unwrap();
    repo_policy::record_listing(&conn, DENIED, "opt_out", "test").unwrap();
    for repo in [DENIED, OPEN] {
        repo_reaper::db::track_pr(7, repo, "earlier").unwrap();
    }
    let agents = ["scout", "judge", "reaper", "smith", "gatekeeper"].map(|role| {
        json!({ "id": role, "name": role, "role": role, "provider": "openai", "model": "test" })
    });
    let team = call(
        &suite,
        "repo-reaper/agents",
        None,
        &json!({ "agents": agents }),
    )
    .await;
    assert!(team.starts_with("200"), "{team}");
    let watch = call(
        &suite,
        "repo-reaper/watch-mode",
        None,
        &json!({ "enabled": true }),
    )
    .await;
    assert!(watch.starts_with("200"), "{watch}");

    let about = |repo: &str| {
        asked
            .lock()
            .unwrap()
            .iter()
            .filter(|request| request.contains(repo))
            .count()
    };
    for ((path, event, denied), (_, _, open)) in routes(DENIED).into_iter().zip(routes(OPEN)) {
        let refused = call(&suite, path, event, &denied).await;
        if event.is_some() {
            // Some webhooks answer first and work later, and RepoReaper does one job at a time.
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let before = about(OPEN);
        let answer = call(&suite, path, event, &open).await;
        for _ in 0..100 {
            if about(OPEN) > before {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(about(OPEN) > before, "{path} went nowhere: {answer}");
        assert_eq!(about(DENIED), 0, "{path} went to {DENIED}: {refused}");
    }
    a_stop_request_counts_after_the_pull_request_is_closed(&suite).await;
}

async fn a_stop_request_counts_after_the_pull_request_is_closed(suite: &Router) {
    for (number, state) in [(1, "committed"), (2, "released")] {
        let repo = format!("acme/{state}");
        sql(&format!(
            "INSERT INTO pr_budget_reservations
             (id, product_slug, repository, run_id, action, status, pr_url, created_at, expires_at, updated_at)
             VALUES ('{state}', 'repo-reaper', '{repo}', 'run', 'open', '{state}',
                     'https://github.com/{repo}/pull/{number}', '1', '9', '1')"
        ));
        let comment = |pull: i64| {
            json!({
                "action": "created", "repository": { "full_name": repo },
                "issue": { "number": pull, "pull_request": {} },
                "comment": {
                    "id": pull, "body": "Please stop opening pull requests here.",
                    "user": { "login": "owner" }, "author_association": "OWNER",
                },
            })
        };
        let hook = "hive-core/webhooks/github/engagements";
        let answer = call(suite, hook, Some("issue_comment"), &comment(number)).await;
        assert!(answer.contains(r#""state":"paused""#), "{state}: {answer}");
        let stranger = call(suite, hook, Some("issue_comment"), &comment(99)).await;
        assert!(
            stranger.contains("artifact_not_owned"),
            "{state}: {stranger}"
        );
    }
}

/// A new route has to be sorted into one of the two groups.
#[test]
fn every_route_is_accounted_for() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/registry/products");
    let checked: BTreeSet<_> = routes(OPEN)
        .into_iter()
        .map(|(path, ..)| path.to_string())
        .collect();
    let mut seen = BTreeSet::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
        let manifest: toml::Value = toml::from_str(&text).unwrap();
        for route in manifest["routes"].as_array().unwrap() {
            let path = route["path"]
                .as_str()
                .unwrap()
                .trim_start_matches("/api/products/");
            if route["method"].as_str() == Some("GET") || path.contains("/auth/") {
                continue;
            }
            assert!(
                checked.contains(path) != stays_here(path),
                "{path}: add it to `routes` if it goes to a repository, or to `STAY_HERE`"
            );
            seen.insert(path.to_string());
        }
    }
    let gone: Vec<_> = checked.difference(&seen).collect();
    assert!(gone.is_empty(), "no longer in a manifest: {gone:?}");
}
