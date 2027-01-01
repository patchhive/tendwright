#![cfg(feature = "suite")]
//! Products ask HiveCore about policy and budgets with a service token. What HiveCore is set to
//! do stays with the operator's key.

use axum::{
    body::Body,
    http::{header, Request},
    Router,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

fn hash(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

async fn send(router: &Router, method: &str, path: &str, credential: (&str, &str)) -> u16 {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(credential.0, credential.1)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    response.status().as_u16()
}

#[tokio::test]
async fn a_service_token_changes_nothing_that_is_the_operators() {
    let db = std::env::temp_dir().join(format!("hivecore-{}.db", std::process::id()));
    std::env::set_var("PATCHHIVE_DB_PATH", &db);
    std::env::set_var("HIVE_CORE_API_KEY_HASH", hash("operator"));
    let saved = json!({
        "id": "svc_1", "name": "hivecore", "hash": hash("service"), "fingerprint": "abc",
        "scopes": ["runs:read", "actions:dispatch"],
        "created_at": "2026-12-01T00:00:00Z", "rotated_at": null, "expires_at": null,
    });
    std::env::set_var("HIVE_CORE_SERVICE_TOKEN_HASH", saved.to_string());
    hive_core::db::init_db().unwrap();
    let (service, operator) = (
        ("X-PatchHive-Service-Token", "service"),
        ("X-API-Key", "operator"),
    );
    let bare = hive_core::router();
    let nested = Router::new().nest("/api/products/hive-core", hive_core::router());

    // Everything that HiveCore itself says needs the operator, and the suite runs.
    let listed = hive_core::pipeline::capabilities().await.0.actions;
    let mut operators: Vec<_> = listed
        .iter()
        .filter(|action| action.requires_approval())
        .map(|action| (action.method.as_str(), action.path.as_str()))
        .collect();
    assert!(operators.contains(&("PUT", "/settings")));
    operators.push(("POST", "/suite-runs"));
    for (method, path) in operators {
        assert_eq!(send(&bare, method, path, service).await, 403, "{path}");
        let path = format!("/api/products/hive-core{path}");
        assert_eq!(send(&nested, method, &path, service).await, 403, "{path}");
    }
    for (method, path) in [("PUT", "/settings"), ("POST", "/suite-runs")] {
        let answer = send(&bare, method, path, operator).await;
        assert!(![401, 403].contains(&answer), "{path} answered {answer}");
    }

    // What products need still works: the token gets past sign-in.
    for path in [
        "/repository-policy/check",
        "/pr-budgets/reservations",
        "/work-items/findings",
        "/engagements/artifacts",
    ] {
        let answer = send(&bare, "POST", path, service).await;
        assert!(![401, 403].contains(&answer), "{path} answered {answer}");
    }
    let _ = std::fs::remove_file(db);
}
