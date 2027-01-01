#![cfg(feature = "suite")]
//! FailGuard lessons and memory policies are a person's call. A product's service token can
//! report and read, and the operator's key can decide.

use axum::{
    body::Body,
    http::{header, Request},
    Router,
};
use patchhive_product_core::auth::SERVICE_SCOPE_DECISIONS_WRITE;
use serde_json::json;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const DECISIONS: [&str; 7] = [
    "/memories/curation",
    "/failguard/lessons",
    "/failguard/candidates/{id}/promote",
    "/failguard/candidates/{id}/dismiss",
    "/failguard/candidates/{id}/reopen",
    "/failguard/guardrails/{id}/retire",
    "/failguard/guardrails/{id}/restore",
];

fn hash(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

async fn post(router: &Router, path: &str, credential: (&str, &str)) -> u16 {
    let request = Request::post(path.replace("{id}", "none"))
        .header(credential.0, credential.1)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    response.status().as_u16()
}

#[tokio::test]
async fn only_the_operator_makes_failguard_decisions() {
    let db = std::env::temp_dir().join(format!("decisions-{}.db", std::process::id()));
    std::env::set_var("PATCHHIVE_DB_PATH", &db);
    std::env::set_var("PATCHHIVE_OPT_OUT_LIST", "off");
    std::env::set_var("REPO_MEMORY_API_KEY_HASH", hash("operator"));
    // As a token made before this rule is saved.
    let saved = json!({
        "id": "svc_1", "name": "hivecore", "hash": hash("service"), "fingerprint": "abc",
        "scopes": ["runs:read", "actions:dispatch"],
        "created_at": "2026-12-01T00:00:00Z", "rotated_at": null, "expires_at": null,
    });
    std::env::set_var("REPO_MEMORY_SERVICE_TOKEN_HASH", saved.to_string());
    let memory = repo_memory::router();
    repo_memory::init_runtime().await.unwrap();

    let (service, operator) = (
        ("X-PatchHive-Service-Token", "service"),
        ("X-API-Key", "operator"),
    );
    for path in DECISIONS {
        assert_eq!(post(&memory, path, service).await, 403, "{path}");
        let answer = post(&memory, path, operator).await;
        assert!(![401, 403].contains(&answer), "{path} answered {answer}");
    }
    // What products do by themselves still works: the token gets past sign-in.
    for path in ["/context", "/failguard/candidates", "/failguard/simulate"] {
        let answer = post(&memory, path, service).await;
        assert!(![401, 403].contains(&answer), "{path} answered {answer}");
    }

    // Inside Tendwright, only HiveCore's token reaches them, after an operator's approval.
    let product = repo_memory::auth::configure_in_process_service_token().unwrap();
    let hivecore = repo_memory::auth::configure_in_process_hivecore_token().unwrap();
    for path in DECISIONS {
        let answer = post(&memory, path, (service.0, &product)).await;
        assert_eq!(answer, 403, "{path}");
        let answer = post(&memory, path, (service.0, &hivecore)).await;
        assert!(![401, 403].contains(&answer), "{path} answered {answer}");
    }

    // HiveCore reads from this list which actions it may pass on, and with what.
    let listed = repo_memory::pipeline::capabilities().await.0.actions;
    let mut decisions: Vec<_> = listed
        .iter()
        .filter(|action| action.required_scopes == [SERVICE_SCOPE_DECISIONS_WRITE])
        .map(|action| action.path.as_str())
        .collect();
    decisions.sort_unstable();
    let mut expected = DECISIONS;
    expected.sort_unstable();
    assert_eq!(decisions, expected);
    let _ = std::fs::remove_file(db);
}
