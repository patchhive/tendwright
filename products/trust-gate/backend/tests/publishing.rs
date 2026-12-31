//! Where TrustGate puts its verdict on a fork's pull request, and what it says when that fails.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    extract::State,
    http::{Method, StatusCode, Uri},
    Json, Router,
};
use patchhive_trust_gate_engine::review::review_diff;
use serde_json::{json, Value};
use trust_gate::{
    db, github,
    models::{GitHubReviewContext, RepoRuleSet},
};

/// The requests that write, the comments, and whether a status is refused.
#[derive(Default)]
struct Hub {
    writes: Vec<String>,
    comments: Vec<Value>,
    refuse: bool,
}
type Shared = Arc<Mutex<Hub>>;

async fn answer(
    State(hub): State<Shared>,
    method: Method,
    uri: Uri,
    body: String,
) -> Result<Json<Value>, StatusCode> {
    let path = uri.path();
    if method == Method::GET {
        let comments = hub.lock().unwrap().comments.clone();
        // Long enough that whoever asks at the same moment gets the same list.
        tokio::time::sleep(Duration::from_millis(200)).await;
        return Ok(Json(comments.into()));
    }
    let hub = &mut *hub.lock().unwrap();
    if path == "/graphql" {
        return Ok(Json(json!({ "data": { "viewer": { "login": "gate" } } })));
    }
    hub.writes.push(path.into());
    if hub.refuse && path.contains("/statuses/") {
        return Err(StatusCode::FORBIDDEN);
    }
    if path.ends_with("/7/comments") {
        let mut comment: Value = serde_json::from_str(&body).unwrap();
        comment["id"] = hub.comments.len().into();
        comment["user"] = json!({ "login": "gate" });
        hub.comments.push(comment);
    }
    Ok(Json(json!({
        "url": "https://api.github.test/x", "html_url": "https://github.test/x",
    })))
}

#[tokio::test]
async fn a_fork_gets_its_status_on_the_base_repository() {
    let seen = Shared::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().fallback(answer).with_state(seen.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let path = std::env::temp_dir().join(format!("trust-gate-{}.db", uuid::Uuid::new_v4()));
    let github_url = format!("http://github.test:{}", address.port());
    std::env::set_var("PATCHHIVE_TEST_GITHUB_API_URL", github_url);
    std::env::set_var("TRUST_GATE_GITHUB_TOKEN_RW", "ghp_write");
    std::env::set_var("TRUST_DB_PATH", path);
    db::init_db().unwrap();
    let http = reqwest::Client::builder()
        .no_proxy()
        .resolve("github.test", address);
    let http = http.build().unwrap();
    let context: GitHubReviewContext = serde_json::from_value(json!({
        "repo": "acme/app", "head_repo": "dev/app", "pr_number": 7, "head_sha": "abc",
    }))
    .unwrap();
    let diff = "diff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-a\n+b\n";
    let rules = RepoRuleSet::default();
    let review = review_diff(
        &http,
        "acme/app",
        diff,
        "test",
        rules,
        "github_pr",
        Some(context),
    )
    .await;

    let report = github::publish_review_outcome(&http, &review).await;
    let writes = [
        "/repos/acme/app/statuses/abc",
        "/repos/acme/app/issues/7/comments",
    ];
    assert_eq!(seen.lock().unwrap().writes, writes);
    assert!(
        report.delivered && report.state == review.recommendation,
        "{report:?}"
    );

    seen.lock().unwrap().refuse = true;
    let report = github::publish_review_outcome(&http, &review).await;
    assert_eq!(report.state, "report_partial");
    assert!(
        !report.delivered && !report.comment_url.is_empty(),
        "{report:?}"
    );

    // Two reviews that finish at the same moment leave one comment.
    seen.lock().unwrap().comments.clear();
    tokio::join!(
        github::publish_review_outcome(&http, &review),
        github::publish_review_outcome(&http, &review)
    );
    assert_eq!(seen.lock().unwrap().comments.len(), 1);
}
