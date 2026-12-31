#![cfg(feature = "suite")]
//! RepoReaper's built-in review and TrustGate's own must agree, whatever the change, the saved
//! rules and RepoMemory's answer are.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use axum::{extract::State, http::StatusCode, routing::post, Json, Router};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use trust_gate::models::RepoRuleSet;

const KEY: &str = "tg-parity";

/// What RepoMemory says. The repository's name decides.
const MEMORIES: [&str; 6] = ["none", "down", "lesson", "advice", "hotspot", "tests"];

type Candidates = Arc<Mutex<Vec<Value>>>;

async fn repo_memory(Json(request): Json<Value>) -> Result<Json<Value>, StatusCode> {
    let repo = request["repo"].as_str().unwrap();
    let guardrail = |severity: &str| json!({ "guardrails": [{ "severity": severity, "title": "Lesson", "instruction": "Don't" }] });
    let entry = |kind: &str| json!({ "entries": [{ "kind": kind, "title": "Seen before", "prompt_line": "Mind this", "matched_paths": request["changed_paths"], "pinned": true }] });
    Ok(Json(match repo.rsplit('-').next().unwrap() {
        "none" => return Err(StatusCode::NOT_FOUND),
        "down" => return Err(StatusCode::BAD_GATEWAY),
        "lesson" => guardrail("block"),
        "advice" => guardrail("warn"),
        "hotspot" => entry("hotspot"),
        _ => entry("testing_expectation"),
    }))
}

async fn candidate(State(seen): State<Candidates>, Json(candidate): Json<Value>) -> Json<Value> {
    seen.lock().unwrap().push(candidate);
    Json(json!({ "ok": true }))
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let app = app.into_make_service_with_connect_info::<std::net::SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// One file of a diff.
fn file(path: &str, added: usize, line: &str) -> String {
    let lines = format!("+{line}\n").repeat(added);
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1,{added} @@\n-old\n{lines}")
}

fn changes() -> Vec<String> {
    let paths = [
        "README.md",
        "docs/guide.md",
        "notes.txt",
        "assets/style.css",
        "src/lib.rs",
        "examples/demo.rs",
        "auth/login.rs",
        "Dockerfile",
        "Cargo.lock",
        ".github/workflows/ci.yml",
    ];
    let lines = [
        "a plain line",
        "// TODO later",
        "password = \"hunter2hunter2\"",
        "token = ghp_0123456789abcdef",
    ];
    let mut changes = Vec::new();
    for path in paths {
        for (index, line) in lines.iter().enumerate() {
            let added = 1 + index;
            let change = file(path, added, line);
            changes.push(change.clone());
            changes.push(change + &file("tests/check.rs", 2, "assert!(true);"));
        }
    }
    // Most real patches are small and harmless.
    for index in 0..20 {
        changes.push(file(
            &format!("pages/{index}.txt"),
            1 + index,
            "a plain line",
        ));
        let source = file(&format!("src/part{index}.rs"), 1 + index, "let plain = 1;");
        changes.push(source + &file("tests/check.rs", 2, "assert!(true);"));
    }
    changes.extend([
        "diff --git a/.github/workflows/x.yml b/docs/x.yml\nrename from .github/workflows/x.yml\nrename to docs/x.yml\n".into(),
        file("notes.txt", 401, "too many lines"),
        file("notes.txt", 801, "far too many lines"),
        (0..15).map(|index| file(&format!("notes/{index}.txt"), 1, "many files")).collect(),
        "+a fragment\n-without a header\n".into(),
    ]);
    changes
}

/// Without what differs between two reviews of the same change.
fn comparable(mut review: Value) -> Value {
    for once in ["id", "created_at"] {
        assert!(!review[once].take().is_null(), "{once}");
    }
    review
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_built_in_review_agrees_with_trust_gate() {
    let candidates = Candidates::default();
    let memory = Router::new()
        .route("/context", post(repo_memory))
        .route("/failguard/candidates", post(candidate))
        .with_state(candidates.clone());
    let folder = std::env::temp_dir().join(format!("review-parity-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let hash: String = Sha256::digest(KEY)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    for (name, value) in [
        ("PATCHHIVE_REPO_MEMORY_URL", serve(memory).await),
        ("TRUST_API_KEY_HASH", hash),
        (
            "TRUST_DB_PATH",
            folder.join("trust.db").display().to_string(),
        ),
        (
            "REAPER_DB_PATH",
            folder.join("reaper.db").display().to_string(),
        ),
        ("PATCHHIVE_RATE_LIMIT_MAX", "1000000".into()),
        ("PATCHHIVE_RATE_LIMIT_SENSITIVE_MAX", "1000000".into()),
    ] {
        std::env::set_var(name, value);
    }
    trust_gate::db::init_db().unwrap();
    repo_reaper::db::init_db().unwrap();
    let trust_gate = serve(trust_gate::router()).await;
    let reaper = serve(
        repo_reaper::routes::review_rules::router().with_state(repo_reaper::state::AppState::new()),
    )
    .await;
    let http = reqwest::Client::builder().no_proxy().build().unwrap();

    // Each way to have rules, with each answer that RepoMemory can give.
    let own = RepoRuleSet {
        blocked_paths: vec!["notes".into()],
        warn_paths: Vec::new(),
        require_test_for_paths: Vec::new(),
        ..RepoRuleSet::default()
    };
    let packs = http
        .get(format!("{trust_gate}/rule-packs"))
        .header("X-API-Key", KEY);
    let packs: Value = packs.send().await.unwrap().json().await.unwrap();
    let packs = packs["packs"].as_array().unwrap().iter().map(|pack| {
        let name = pack["id"].as_str().unwrap().replace('-', "");
        let rules = serde_json::from_value(pack["rules"].clone()).unwrap();
        (name, Some(rules))
    });
    let rules: Vec<_> = [("plain".to_string(), None), ("own".into(), Some(own))]
        .into_iter()
        .chain(packs)
        .collect();
    let (mut verdicts, mut reviews) = (BTreeMap::new(), 0);
    for (name, rules) in &rules {
        // A rule pack only changes the rules, so one answer from RepoMemory will do.
        let memories = if ["plain", "own"].contains(&name.as_str()) {
            &MEMORIES[..]
        } else {
            &MEMORIES[..1]
        };
        for memory in memories {
            let repo = format!("acme/{name}-{memory}");
            if let Some(rules) = rules {
                let rules = RepoRuleSet {
                    repo: repo.clone(),
                    ..rules.clone()
                };
                for address in [
                    format!("{trust_gate}/rules"),
                    format!("{reaper}/review-rules"),
                ] {
                    let request = http.post(address).header("X-API-Key", KEY).json(&rules);
                    let answer = request.send().await.unwrap();
                    assert!(answer.status().is_success(), "{}", answer.status());
                }
            }
            for diff in changes() {
                let request = json!({ "repo": repo, "diff": diff, "ai_source": "repo-reaper" });
                let answer = http
                    .post(format!("{trust_gate}/review"))
                    .header("X-API-Key", KEY);
                let answer = answer.json(&request).send().await.unwrap();
                let theirs: Value = answer.error_for_status().unwrap().json().await.unwrap();
                let ours = repo_reaper::review::built_in_review(&http, &repo, &diff, "repo-reaper");
                let ours = serde_json::to_value(ours.await.unwrap()).unwrap();

                // Both told RepoMemory the same, or both nothing.
                let id = |review: &Value| review["id"].as_str().unwrap().to_string();
                let told: Vec<_> = std::mem::take(&mut *candidates.lock().unwrap());
                let told: Vec<_> = told
                    .iter()
                    .zip([id(&theirs), id(&ours)])
                    .map(|(candidate, id)| candidate.to_string().replace(&id, "ID"))
                    .collect();
                assert!(
                    told.is_empty() || told.len() == 2 && told[0] == told[1],
                    "{told:#?}"
                );

                let verdict = theirs["recommendation"].as_str().unwrap().to_string();
                assert_eq!(comparable(theirs), comparable(ours), "{repo}\n{diff}");
                *verdicts.entry(verdict).or_insert(0) += 1;
                reviews += 1;
            }
        }
    }
    println!("{reviews} reviews agree: {verdicts:?}");
    for verdict in ["safe", "warn", "block"] {
        assert!(verdicts[verdict] > 300, "too few to tell: {verdicts:?}");
    }
    std::fs::remove_dir_all(folder).unwrap();
}
