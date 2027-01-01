#![cfg(feature = "suite")]
//! The operator stops the whole suite through HiveCore, which asks each product over HTTP.

use std::collections::HashMap;

use axum::{
    body::{to_bytes, Body},
    http::{header, Request},
    Router,
};
use patchhive_product_core::{
    activity, emergency_stop::refusal, hivecore_kernel::DeploymentTopology,
    peer_service::PeerServiceAuth,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

async fn call(hive: &Router, method: &str, path: &str, body: Value) -> (u16, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("X-API-Key", "operator")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = hive.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    (status, body.get("data").unwrap_or(&body).clone())
}

fn product<'a>(status: &'a Value, slug: &str) -> &'a Value {
    let products = status["products"].as_array().unwrap();
    products
        .iter()
        .find(|item| item["product"] == slug)
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_operator_stops_the_suite_and_ends_the_stop() {
    let db = std::env::temp_dir().join(format!("emergency-stop-{}.db", std::process::id()));
    std::env::set_var("PATCHHIVE_DB_PATH", &db);
    std::env::set_var("PATCHHIVE_OPT_OUT_LIST", "off");
    let hash = Sha256::digest(b"operator");
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    for name in ["HIVE_CORE", "TRUST", "MERGE_KEEPER", "REAPER", "REVIEW_BEE"] {
        std::env::set_var(format!("{name}_API_KEY_HASH"), &hash);
    }
    trust_gate::db::init_db().unwrap();
    merge_keeper::db::init_db().unwrap();
    repo_reaper::db::init_db().unwrap();
    review_bee::db::init_db().unwrap();

    // ReviewBee has its token, but nobody answers for it.
    let products = Router::new()
        .nest("/api/products/trust-gate", trust_gate::router())
        .nest("/api/products/merge-keeper", merge_keeper::router())
        .nest("/api/products/repo-reaper", repo_reaper::router());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    patchhive_product_core::proxy_bypass::exempt_runtime_address(&base);
    tokio::spawn(async move { axum::serve(listener, products).await.unwrap() });
    let tokens = [
        (
            "trust-gate",
            trust_gate::auth::configure_in_process_hivecore_token(),
        ),
        (
            "merge-keeper",
            merge_keeper::auth::configure_in_process_hivecore_token(),
        ),
        (
            "repo-reaper",
            repo_reaper::auth::configure_in_process_hivecore_token(),
        ),
        (
            "review-bee",
            review_bee::auth::configure_in_process_hivecore_token(),
        ),
    ];
    let auth = tokens.map(|(slug, token)| {
        let auth = PeerServiceAuth::service_token(token.unwrap()).unwrap();
        (slug.to_string(), auth)
    });
    hive_core::init_runtime_with_configuration(hive_core::RuntimeConfiguration {
        topology: DeploymentTopology::UnifiedInProcess,
        suite_base_url: Some(base),
        in_process_product_auth: HashMap::from(auth),
    })
    .await
    .unwrap();
    let hive = hive_core::router();
    let stop = "/governance/emergency-stop";

    let (code, status) = call(&hive, "GET", stop, json!({})).await;
    assert_eq!(
        (code, &status["on"], &status["stop"]),
        (200, &json!(false), &Value::Null)
    );

    // One job that cannot be cancelled, and one of a product that only reads.
    let _review = activity::begin("trust-gate", Some("acme/app"));
    let _scan = activity::begin("signal-hive", None);
    let (code, status) = call(&hive, "POST", stop, json!({ "reason": "A leaked token" })).await;
    assert_eq!((code, &status["on"]), (200, &json!(true)), "{status}");
    assert!(refusal().unwrap().contains("A leaked token"));
    for slug in ["trust-gate", "merge-keeper", "repo-reaper"] {
        assert_eq!(product(&status, slug)["confirmed"], true, "{status}");
    }
    let job = &product(&status, "trust-gate")["operations"][0];
    assert_eq!(
        (&job["state"], &job["repository"]),
        (&json!("cannot_cancel"), &json!("acme/app"))
    );
    assert_eq!(product(&status, "repo-reaper")["operations"], json!([]));
    assert_eq!(status["reading"][0]["kind"], "signal-hive");

    // Silence is unknown, and not that nothing was running.
    let silent = product(&status, "review-bee");
    assert_eq!(
        (&silent["confirmed"], &silent["operations"]),
        (&json!(false), &Value::Null)
    );
    assert!(
        silent["problem"].as_str().unwrap().contains("404"),
        "{silent}"
    );

    // Resuming is not the way out of it.
    let suite = json!({ "target": { "scope": "suite" }, "reason": "" });
    let (code, refused) = call(&hive, "POST", "/governance/resume", suite.clone()).await;
    assert_eq!(code, 409, "{refused}");

    let end = "/governance/emergency-stop/end";
    assert_eq!(
        call(&hive, "POST", end, json!({ "id": "older" })).await.0,
        409
    );
    assert!(refusal().is_some());
    let id = json!({ "id": status["stop"]["id"] });
    let (code, status) = call(&hive, "POST", end, id).await;
    assert_eq!((code, &status["on"]), (200, &json!(false)), "{status}");
    assert!(refusal().is_none() && status["stop"]["ended_at"].is_string());

    // New work waits for its own decision.
    let (_, home) = call(&hive, "GET", "/home", json!({})).await;
    assert_eq!(
        (&home["emergency_stop"], &home["pause"]),
        (&json!(""), &json!("Emergency stop: A leaked token"))
    );
    assert_eq!(
        call(&hive, "POST", "/governance/resume", suite).await.0,
        200
    );
    let (_, home) = call(&hive, "GET", "/home", json!({})).await;
    assert_eq!(home["pause"], "");
    let _ = std::fs::remove_file(db);
}
