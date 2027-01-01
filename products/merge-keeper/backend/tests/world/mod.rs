//! A small stand-in for GitHub with one pull request, acme/app#7, and a MergeKeeper that reads it.
#![allow(dead_code)] // Each test program uses its own part.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    Json, Router,
};
use merge_keeper::{
    db,
    models::MergeAssessment,
    pipeline::assessment::{run_github_pr_assessment, AssessmentRunRequest},
    state::AppState,
};
use serde_json::{json, Value};

pub const REPO: &str = "acme/app";
/// The account that MergeKeeper's token belongs to, and the one of its GitHub App.
pub const BOT: &str = "keeper-bot";
pub const APP: &str = "keeper-app[bot]";

pub struct World {
    /// The pull request, as GitHub describes it.
    pub pull: Value,
    /// Statuses that others put on the commit.
    pub others: Vec<Value>,
    /// Check runs of others.
    pub runs: Vec<Value>,
    /// What ReviewBee, TrustGate and RepoMemory answer, by the end of their address.
    pub peers: Value,
    /// Statuses and check runs that MergeKeeper sent: repository, and what it said.
    pub signals: Vec<(String, Value)>,
    /// Author and text. The position is the comment's id.
    pub comments: Vec<(String, String)>,
    /// Attempts to change somebody else's comment.
    pub trespasses: usize,
    /// What GitHub refuses, as the start of `METHOD path`.
    pub refused: Vec<&'static str>,
    /// Ruleset rules of the base branch.
    pub rules: Value,
    /// Checks that the older branch protection requires.
    pub protected: Vec<&'static str>,
    /// GitHub's own summary of the reviews, and reviews it waits for from code owners.
    pub review_decision: Value,
    pub waiting_owners: usize,
    pub reviews: Value,
    /// Whether MergeKeeper is set to ask for an approval.
    pub approval_required: bool,
}

#[derive(Clone)]
pub struct Hub {
    pub world: Arc<Mutex<World>>,
    pub app: AppState,
}

fn reply(
    world: &mut World,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: &Value,
) -> Response {
    let path = uri.path();
    let request = format!("{method} {path}");
    if let Some(peer) = path.strip_prefix("/peers/") {
        return match world.peers.get(peer) {
            Some(answer) => Json(answer).into_response(),
            None => (StatusCode::SERVICE_UNAVAILABLE, "restarting").into_response(),
        };
    }
    let token = headers["authorization"].to_str().unwrap();
    let writer = if token.contains("ghs_") { APP } else { BOT };
    if world.refused.iter().any(|start| request.starts_with(start)) {
        return (StatusCode::FORBIDDEN, "not for this token").into_response();
    }
    if path == "/graphql" {
        let query = body["query"].as_str().unwrap();
        let owners = vec![json!({ "asCodeOwner": true }); world.waiting_owners];
        return Json(json!({ "data": {
            "viewer": query.contains("viewer").then(|| json!({ "login": writer })),
            "repository": { "pullRequest": {
                "reviewThreads": { "nodes": [], "pageInfo": { "hasNextPage": false } },
                "reviewDecision": world.review_decision,
                "reviewRequests": { "nodes": owners },
            } },
        } }))
        .into_response();
    }
    let parts: Vec<&str> = path.trim_start_matches("/repos/").splitn(3, '/').collect();
    let repo = format!("{}/{}", parts[0], parts[1]);
    let writes = method == Method::POST;
    let rest = parts[2];
    if let Some(id) = rest.strip_prefix("issues/comments/") {
        let comment = &mut world.comments[id.parse::<usize>().unwrap()];
        if comment.0 != writer {
            world.trespasses += 1;
            return (StatusCode::FORBIDDEN, "not yours").into_response();
        }
        comment.1 = body["body"].as_str().unwrap().into();
        return Json(json!({ "html_url": format!("https://github.test/comment/{id}") }))
            .into_response();
    }
    Json(match rest {
        "pulls/7" if headers["accept"].to_str().unwrap().contains("diff") => {
            return "+++ b/app.txt\n".into_response();
        }
        "pulls/7" => world.pull.clone(),
        "pulls/7/reviews" => world.reviews.clone(),
        "issues/7/comments" if writes => {
            let text = body["body"].as_str().unwrap().into();
            world.comments.push((writer.into(), text));
            json!({ "html_url": format!("https://github.test/comment/{}", world.comments.len() - 1) })
        }
        "issues/7/comments" => (world.comments.iter().enumerate())
            .map(|(id, (author, text))| json!({ "id": id, "user": { "login": author }, "body": text }))
            .collect(),
        "rules/branches/main" => world.rules.clone(),
        "branches/main" => json!({ "protection": {
            "required_status_checks": { "contexts": world.protected },
        } }),
        _ if writes && (rest.starts_with("statuses/") || rest == "check-runs") => {
            world.signals.push((repo, body.clone()));
            json!({ "url": "https://api.github.test/signal", "html_url": "https://github.test/signal" })
        }
        _ if rest.ends_with("/status") => {
            let own = world.signals.iter().rev().find(|(_, sent)| sent["context"].is_string());
            let statuses: Vec<_> = (world.others.iter()).chain(own.map(|(_, sent)| sent)).collect();
            // GitHub gives at most 100 on a page.
            let second = uri.query().is_some_and(|query| query.contains("page=2"));
            let page = statuses.chunks(100).nth(second.into()).unwrap_or_default();
            json!({ "state": "", "statuses": page })
        }
        _ if rest.ends_with("/check-runs") => {
            let own = world.signals.iter().rev().find(|(_, sent)| sent["name"].is_string());
            let runs: Vec<_> = (world.runs.iter()).chain(own.map(|(_, sent)| sent)).collect();
            json!({ "check_runs": runs })
        }
        _ => return (StatusCode::NOT_FOUND, request).into_response(),
    })
    .into_response()
}

async fn answer(
    State(world): State<Arc<Mutex<World>>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Response {
    let body = serde_json::from_str(&body).unwrap_or_default();
    let answer = reply(&mut world.lock().unwrap(), &method, &uri, &headers, &body);
    if method == Method::GET && uri.path().ends_with("/comments") {
        // Long enough that whoever asks at the same moment gets the same list.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    answer
}

/// Call once per test program: the address of GitHub is read once.
pub async fn start(write_token: &str) -> Hub {
    let world = Arc::new(Mutex::new(World {
        pull: json!({
            "state": "open", "merged": false, "draft": false, "mergeable": true, "mergeable_state": "clean",
            "title": "Fix", "html_url": "https://github.test/acme/app/pull/7", "changed_files": 1,
            "head": { "sha": "abc", "ref": "fix", "repo": { "full_name": REPO } }, "base": { "ref": "main" },
        }),
        others: vec![json!({ "context": "ci", "state": "success" })],
        runs: Vec::new(),
        peers: json!({}),
        signals: Vec::new(),
        comments: Vec::new(),
        trespasses: 0,
        refused: Vec::new(),
        rules: json!([]),
        protected: Vec::new(),
        review_decision: Value::Null,
        waiting_owners: 0,
        reviews: json!([{
            "id": 1, "state": "APPROVED", "user": { "login": "ana" }, "submitted_at": "2026-01-01",
        }]),
        approval_required: true,
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().fallback(answer).with_state(world.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let path = std::env::temp_dir().join(format!("merge-keeper-world-{}.db", uuid::Uuid::new_v4()));
    let github = format!("http://github.test:{}", address.port());
    std::env::set_var("PATCHHIVE_TEST_GITHUB_API_URL", github);
    std::env::set_var("PATCHHIVE_GITHUB_TOKEN_RO", "read");
    std::env::set_var("MERGE_KEEPER_GITHUB_TOKEN_RW", write_token);
    std::env::set_var("MERGE_KEEPER_DB_PATH", path);
    db::init_db().unwrap();
    let http = reqwest::Client::builder()
        .no_proxy()
        .resolve("github.test", address);
    let app = AppState {
        http: http.build().unwrap(),
    };
    Hub { world, app }
}

impl Hub {
    pub fn change(&self, change: impl FnOnce(&mut World)) {
        change(&mut self.world.lock().unwrap());
    }

    /// Everything that is on GitHub from MergeKeeper: the states it sent, and the comments.
    pub fn published(&self) -> (Vec<String>, Vec<String>) {
        let world = self.world.lock().unwrap();
        let state = |sent: &Value| sent.get("state").or(sent.get("conclusion")).cloned();
        let states = world.signals.iter().filter_map(|(_, sent)| state(sent));
        let comments = world.comments.iter().map(|(_, text)| text.clone());
        (
            states.map(|state| state.as_str().unwrap().into()).collect(),
            comments.collect(),
        )
    }

    /// What MergeKeeper does when GitHub sends this event.
    pub async fn event(&self, event: &str, action: &str) -> MergeAssessment {
        let request = AssessmentRunRequest {
            repo: REPO.into(),
            pr_number: 7,
            publish_report: true,
            approval_required: self.world.lock().unwrap().approval_required,
            trigger: "github_webhook".into(),
            event: event.into(),
            action: action.into(),
        };
        run_github_pr_assessment(&self.app, request).await.unwrap()
    }
}
