patchhive_product_core::define_api_key_auth_module! {
    pub mod auth {
        patchhive_product_core::auth::ApiKeyAuthConfig::new("TRUST_API_KEY_HASH", "tg-")
            .with_service_token("TRUST_SERVICE_TOKEN_HASH", "tg-svc-")
            .with_service_default_name("hivecore")
            .with_service_dispatch_paths([
                "/review",
                "/review/github/pr",
                "/reviews/changes",
                "/webhooks/github",
                "/emergency-stop",
                "/api/products/trust-gate/review",
                "/api/products/trust-gate/review/github/pr",
                "/api/products/trust-gate/reviews/changes",
                "/api/products/trust-gate/webhooks/github",
                "/api/products/trust-gate/emergency-stop",
            ])
            .with_unauthorized_message("Unauthorized — provide X-API-Key or X-PatchHive-Service-Token.")
            .with_public_paths([
                "/health",
                "/auth/login",
                "/auth/status",
                "/auth/generate-key",
                "/auth/generate-service-token",
                "/auth/rotate-service-token",
                "/startup/checks",
                "/capabilities",
                "/webhooks/github",
                "/api/products/trust-gate/health",
                "/api/products/trust-gate/auth/login",
                "/api/products/trust-gate/auth/status",
                "/api/products/trust-gate/auth/generate-key",
                "/api/products/trust-gate/auth/generate-service-token",
                "/api/products/trust-gate/auth/rotate-service-token",
                "/api/products/trust-gate/startup/checks",
                "/api/products/trust-gate/capabilities",
                "/api/products/trust-gate/webhooks/github",
            ])
    }
}

pub mod db;
pub mod github;
pub mod models;
pub mod pipeline;
pub mod startup;
pub mod state;

use anyhow::Result;
use axum::{
    http::StatusCode,
    middleware,
    response::Response,
    routing::{delete, get, post},
    Json, Router,
};
use patchhive_product_core::history::{flagged, HistoryResult, Rows};
use patchhive_product_core::rate_limit::rate_limit_middleware;
use patchhive_product_core::specialist_routes::{
    standard_specialist_router, SpecialistRouteHandlers,
};
use patchhive_product_core::startup::{log_checks, StartupChecks};
use serde_json::json;

use crate::{
    auth::{
        auth_enabled, generate_and_save_key, generate_and_save_service_token,
        rotate_and_save_service_token, service_auth_enabled,
        service_token_generation_allowed_from_peer, service_token_rotation_allowed_from_peer,
        verify_token,
    },
    models::{report_template_variables, RepoRuleSet, ReportTemplateSet},
    state::AppState,
};

pub static STARTUP_CHECKS: StartupChecks = StartupChecks::new();

/// Look at the settings again, after one was saved while this runs.
pub async fn recheck_settings() {
    STARTUP_CHECKS.renew(startup::validate_config(&reqwest::Client::new()).await);
}

pub async fn init_runtime() -> Result<()> {
    db::init_db()?;
    patchhive_product_core::emergency_stop::restore(db::db_path().as_ref())?;
    let mut checks = startup::validate_config(&reqwest::Client::new()).await;
    checks.push(patchhive_product_core::opt_out_list::start(db::db_path().as_ref()).await);
    log_checks(&checks);
    STARTUP_CHECKS.set(checks);
    Ok(())
}

pub fn router() -> Router {
    standard_specialist_router(SpecialistRouteHandlers {
        auth_status: get(auth_status),
        login: post(login),
        generate_key: post(gen_key),
        generate_service_token: post(gen_service_token),
        rotate_service_token: post(rotate_service_token),
        health: get(health),
        startup_checks: get(startup_checks_route),
        capabilities: get(pipeline::capabilities),
        runs: get(pipeline::runs),
        run_detail: get(pipeline::history_detail),
        overview: get(overview),
        history: get(pipeline::history),
        history_detail: get(pipeline::history_detail),
    })
    .route("/rule-packs", get(pipeline::rule_packs))
    .route("/rules", get(list_rules).post(save_rules))
    .route("/rules/{*repo}", delete(delete_rules))
    .route("/templates", get(list_templates).post(save_templates))
    .route("/templates/{*repo}", delete(delete_templates))
    .route("/review", post(pipeline::review))
    .route("/review/github/pr", post(pipeline::review_github_pr))
    .route("/reviews/changes", post(pipeline::reviewed_changes))
    .route("/webhooks/github", post(pipeline::github_webhook))
    .route(
        patchhive_product_core::emergency_stop::PATH,
        patchhive_product_core::emergency_stop::route("trust-gate", db::db_path()),
    )
    .layer(middleware::from_fn(auth::auth_middleware))
    .layer(middleware::from_fn(rate_limit_middleware))
    .with_state(AppState::new())
}

async fn auth_status() -> Json<serde_json::Value> {
    Json(auth::auth_status_payload())
}

#[derive(serde::Deserialize)]
struct LoginBody {
    api_key: String,
}

async fn login(Json(body): Json<LoginBody>) -> Result<Json<serde_json::Value>, StatusCode> {
    if !auth_enabled() {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    if !verify_token(&body.api_key) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(Json(
        json!({"ok": true, "auth_enabled": true, "auth_configured": true}),
    ))
}

async fn gen_key(
    headers: axum::http::HeaderMap,
    peer: patchhive_product_core::auth::ClientConnectInfo,
) -> Result<Json<serde_json::Value>, patchhive_product_core::auth::JsonApiError> {
    if auth_enabled() {
        return Err(patchhive_product_core::auth::auth_already_configured_error());
    }
    let peer_addr = patchhive_product_core::auth::peer_addr_from_connect_info(peer);
    if !auth::bootstrap_request_allowed_from_peer(&headers, peer_addr) {
        return Err(patchhive_product_core::auth::bootstrap_localhost_required_error());
    }
    let key = generate_and_save_key()
        .map_err(|err| patchhive_product_core::auth::key_generation_failed_error(&err))?;
    Ok(Json(
        json!({"api_key": key, "message": "Store this — it won't be shown again"}),
    ))
}

async fn gen_service_token(
    headers: axum::http::HeaderMap,
    peer: patchhive_product_core::auth::ClientConnectInfo,
) -> Result<Json<serde_json::Value>, patchhive_product_core::auth::JsonApiError> {
    if service_auth_enabled() {
        return Err(patchhive_product_core::auth::service_auth_already_configured_error());
    }
    let peer_addr = patchhive_product_core::auth::peer_addr_from_connect_info(peer);
    if !service_token_generation_allowed_from_peer(&headers, peer_addr) {
        return Err(patchhive_product_core::auth::service_token_generation_forbidden_error());
    }
    let token = generate_and_save_service_token()
        .map_err(|err| patchhive_product_core::auth::service_token_generation_failed_error(&err))?;
    Ok(Json(json!({
        "service_token": token,
        "message": "Store this for HiveCore or other PatchHive service callers — it won't be shown again"
    })))
}

async fn rotate_service_token(
    headers: axum::http::HeaderMap,
    peer: patchhive_product_core::auth::ClientConnectInfo,
) -> Result<Json<serde_json::Value>, patchhive_product_core::auth::JsonApiError> {
    if !service_auth_enabled() {
        return Err(patchhive_product_core::auth::service_auth_not_configured_error());
    }
    let peer_addr = patchhive_product_core::auth::peer_addr_from_connect_info(peer);
    if !service_token_rotation_allowed_from_peer(&headers, peer_addr) {
        return Err(patchhive_product_core::auth::service_token_rotation_forbidden_error());
    }
    let token = rotate_and_save_service_token()
        .map_err(|err| patchhive_product_core::auth::service_token_rotation_failed_error(&err))?;
    Ok(Json(json!({
        "service_token": token,
        "message": "Store this replacement service token for HiveCore or other PatchHive service callers — it won't be shown again"
    })))
}

async fn health() -> Json<serde_json::Value> {
    let errors = STARTUP_CHECKS.errors();
    // Without an answer the counts are null, not zero.
    let reviews = db::list_reviews().ok();
    let review_count = db::review_count().ok();
    let rule_count = db::rule_count().ok();
    let template_count = db::template_count().ok();
    let db_ok = reviews.is_some()
        && review_count.is_some()
        && rule_count.is_some()
        && template_count.is_some()
        && db::health_check();
    let github_verified = STARTUP_CHECKS.github_verified();

    Json(json!({
        "status": if errors > 0 || !db_ok { "degraded" } else { "ok" },
        "version": env!("CARGO_PKG_VERSION"),
        "product": "TrustGate by PatchHive",
        "review_count": review_count,
        "rules_count": rule_count,
        "template_count": template_count,
        "repo_count": reviews.map(|reviews| pipeline::unique_repos(&reviews.items)),
        "auth_enabled": auth_enabled(),
        "config_errors": errors,
        "db_ok": db_ok,
        "db_path": db::db_path(),
        "mode": "review-first",
        "github_ready": github_verified,
        "github": {
            "token_configured": github::github_token_configured(),
            "token_verified": github_verified,
            "webhook_secret_configured": github::webhook_secret_configured(),
            "public_url_configured": std::env::var("TRUSTGATE_PUBLIC_URL")
                .ok()
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false),
            "report_publish_configured": github::report_publish_configured(),
        }
    }))
}

async fn startup_checks_route() -> Json<serde_json::Value> {
    Json(
        json!({"checks": patchhive_product_core::opt_out_list::with_current_state(
            STARTUP_CHECKS.all(),
            crate::db::db_path().as_ref(),
        )}),
    )
}

async fn overview() -> HistoryResult<Response> {
    let Rows {
        items: reviews,
        unreadable,
    } = db::list_reviews()?;
    let decision_count = |recommendation: &str| {
        reviews
            .iter()
            .filter(|review| review.recommendation == recommendation)
            .count()
    };
    let overview = json!({
        "counts": {
            "reviews": reviews.len(),
            "repos": pipeline::unique_repos(&reviews),
            "safe": decision_count("safe"),
            "warn": decision_count("warn"),
            "block": decision_count("block"),
            "rules": db::rule_count()?,
            "templates": db::template_count()?,
        }
    });
    Ok(flagged(unreadable, overview))
}

async fn list_rules() -> HistoryResult<Json<serde_json::Value>> {
    Ok(Json(json!({
        "rules": db::list_rules()?,
    })))
}

async fn list_templates() -> HistoryResult<Json<serde_json::Value>> {
    Ok(Json(json!({
        "templates": db::list_report_templates()?,
        "defaults": ReportTemplateSet::default(),
        "variables": report_template_variables(),
    })))
}

async fn save_rules(
    Json(mut body): Json<RepoRuleSet>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let Some(repo) = db::normalize_repo_name(&body.repo) else {
        return Err(StatusCode::BAD_REQUEST);
    };

    body.repo = repo.clone();
    db::save_rules(&repo, &body).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "ok": true, "repo": repo })))
}

async fn save_templates(
    Json(mut body): Json<ReportTemplateSet>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let Some(repo) = db::normalize_repo_name(&body.repo) else {
        return Err(StatusCode::BAD_REQUEST);
    };

    if body.check_title_template.trim().is_empty()
        || body.check_summary_template.trim().is_empty()
        || body.comment_template.trim().is_empty()
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    body.repo = repo.clone();
    db::save_report_templates(&repo, &body).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "ok": true, "repo": repo })))
}

async fn delete_rules(
    axum::extract::Path(repo): axum::extract::Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let Some(repo) = db::normalize_repo_name(&repo) else {
        return Err(StatusCode::BAD_REQUEST);
    };

    db::delete_rules(&repo).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_templates(
    axum::extract::Path(repo): axum::extract::Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let Some(repo) = db::normalize_repo_name(&repo) else {
        return Err(StatusCode::BAD_REQUEST);
    };

    db::delete_report_templates(&repo).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "ok": true })))
}
