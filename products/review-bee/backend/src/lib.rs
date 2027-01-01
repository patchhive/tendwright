patchhive_product_core::define_api_key_auth_module! {
    pub mod auth {
        patchhive_product_core::auth::ApiKeyAuthConfig::new("REVIEW_BEE_API_KEY_HASH", "review-bee-")
            .with_service_token("REVIEW_BEE_SERVICE_TOKEN_HASH", "review-bee-svc-")
            .with_service_default_name("hivecore")
            .with_service_dispatch_paths([
                "/review/github/pr",
                "/webhooks/github",
                "/emergency-stop",
                "/api/products/review-bee/review/github/pr",
                "/api/products/review-bee/webhooks/github",
                "/api/products/review-bee/emergency-stop",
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
                "/api/products/review-bee/health",
                "/api/products/review-bee/auth/login",
                "/api/products/review-bee/auth/status",
                "/api/products/review-bee/auth/generate-key",
                "/api/products/review-bee/auth/generate-service-token",
                "/api/products/review-bee/auth/rotate-service-token",
                "/api/products/review-bee/startup/checks",
                "/api/products/review-bee/capabilities",
                "/api/products/review-bee/webhooks/github",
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
    middleware,
    routing::{get, post},
    Router,
};
use patchhive_product_core::rate_limit::rate_limit_middleware;
use patchhive_product_core::specialist_routes::{
    standard_specialist_router, SpecialistRouteHandlers,
};
use patchhive_product_core::startup::{log_checks, StartupChecks};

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
        auth_status: get(pipeline::auth_status),
        login: post(pipeline::login),
        generate_key: post(pipeline::gen_key),
        generate_service_token: post(pipeline::gen_service_token),
        rotate_service_token: post(pipeline::rotate_service_token),
        health: get(pipeline::health),
        startup_checks: get(pipeline::startup_checks_route),
        capabilities: get(pipeline::capabilities),
        runs: get(pipeline::runs),
        run_detail: get(pipeline::history_detail),
        overview: get(pipeline::overview),
        history: get(pipeline::history),
        history_detail: get(pipeline::history_detail),
    })
    .route("/review/github/pr", post(pipeline::review_github_pr))
    .route("/webhooks/github", post(pipeline::github_webhook))
    .route(
        patchhive_product_core::emergency_stop::PATH,
        patchhive_product_core::emergency_stop::route("review-bee", db::db_path()),
    )
    .layer(middleware::from_fn(auth::auth_middleware))
    .layer(middleware::from_fn(rate_limit_middleware))
    .with_state(state::AppState::new())
}
