// routes.rs - Route handlers for VulnTriage

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use patchhive_product_core::contract;
use patchhive_product_core::history::{flagged, HistoryResult, Rows};
use serde_json::json;

use crate::{
    auth::{
        auth_enabled, generate_and_save_key, generate_and_save_service_token,
        rotate_and_save_service_token, service_auth_enabled,
        service_token_generation_allowed_from_peer, service_token_rotation_allowed_from_peer,
        verify_token,
    },
    db, github,
    models::{HistoryItem, ScanRequest, VulnScanResult},
    state::AppState,
    STARTUP_CHECKS,
};

use super::{analysis::build_scan_result, utils::valid_repo, ApiError, JsonResult};

#[derive(serde::Deserialize)]
pub struct LoginBody {
    api_key: String,
}

pub async fn capabilities() -> Json<contract::ProductCapabilities> {
    Json(contract::capabilities(
        "vuln-triage",
        "VulnTriage",
        env!("CARGO_PKG_VERSION"),
        vec![contract::action(
            "scan_github_findings",
            "Scan GitHub findings",
            "POST",
            "/scan/github/findings",
            "Rank code scanning and dependency alerts into a practical security queue.",
            true,
            contract::ActionSafety::automatic(contract::ActionEffect::WritesLocalState),
        )
        .scheduleable(true)
        .credential_requirements(["github:security_events:read", "github:dependabot:read"])],
        vec![
            contract::link("overview", "Overview", "/overview"),
            contract::link("history", "History", "/history"),
        ],
    ))
}

pub async fn runs() -> HistoryResult<Json<contract::ProductRunsResponse>> {
    Ok(Json(contract::finished_runs_from_history(
        "vuln-triage",
        db::history(30)?,
    )))
}

pub async fn auth_status() -> Json<serde_json::Value> {
    Json(crate::auth::auth_status_payload())
}

pub async fn login(Json(body): Json<LoginBody>) -> Result<Json<serde_json::Value>, StatusCode> {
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

pub async fn gen_key(
    headers: HeaderMap,
    peer: patchhive_product_core::auth::ClientConnectInfo,
) -> Result<Json<serde_json::Value>, patchhive_product_core::auth::JsonApiError> {
    if auth_enabled() {
        return Err(patchhive_product_core::auth::auth_already_configured_error());
    }
    let peer_addr = patchhive_product_core::auth::peer_addr_from_connect_info(peer);
    if !crate::auth::bootstrap_request_allowed_from_peer(&headers, peer_addr) {
        return Err(patchhive_product_core::auth::bootstrap_localhost_required_error());
    }
    let key = generate_and_save_key()
        .map_err(|err| patchhive_product_core::auth::key_generation_failed_error(&err))?;
    Ok(Json(
        json!({"api_key": key, "message": "Store this — it won't be shown again"}),
    ))
}

pub async fn gen_service_token(
    headers: HeaderMap,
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

pub async fn rotate_service_token(
    headers: HeaderMap,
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

pub async fn health() -> Json<serde_json::Value> {
    let errors = STARTUP_CHECKS.errors();
    // Without an answer the counts are null, not zero.
    let counts = db::overview_counts().ok();
    let db_ok = counts.is_some() && db::health_check();
    let github_verified = STARTUP_CHECKS.github_verified();

    Json(json!({
        "status": if errors > 0 || !db_ok { "degraded" } else { "ok" },
        "version": env!("CARGO_PKG_VERSION"),
        "product": "VulnTriage by PatchHive",
        "auth_enabled": auth_enabled(),
        "config_errors": errors,
        "db_ok": db_ok,
        "db_path": db::db_path(),
        "github_ready": github_verified,
        "github": {
            "token_configured": github::github_token_configured(),
            "token_verified": github_verified,
        },
        "scan_count": counts.as_ref().map(|counts| counts.scans),
        "repo_count": counts.as_ref().map(|counts| counts.repos),
        "tracked_finding_count": counts.as_ref().map(|counts| counts.tracked_findings),
        "fix_now_count": counts.as_ref().map(|counts| counts.fix_now),
        "plan_next_count": counts.as_ref().map(|counts| counts.plan_next),
        "watch_count": counts.as_ref().map(|counts| counts.watch),
        "mode": "security-triage",
    }))
}

pub async fn startup_checks_route() -> Json<serde_json::Value> {
    Json(
        json!({"checks": patchhive_product_core::opt_out_list::with_current_state(
            STARTUP_CHECKS.all(),
            crate::db::db_path().as_ref(),
        )}),
    )
}

pub async fn overview() -> HistoryResult<Response> {
    let (unreadable, overview) = db::overview()?;
    Ok(flagged(unreadable, overview))
}

pub async fn history() -> HistoryResult<Rows<HistoryItem>> {
    db::history(30)
}

pub async fn history_detail(Path(id): Path<String>) -> JsonResult<VulnScanResult> {
    db::get_scan(&id)?
        .map(Json)
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "VulnTriage scan not found"))
}

pub async fn scan_github_findings(
    State(state): State<AppState>,
    Json(request): Json<ScanRequest>,
) -> JsonResult<VulnScanResult> {
    let repo = request.repo.trim();
    if !valid_repo(repo) {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Repository must be in owner/name format.",
        ));
    }
    if !request.include_code_scanning && !request.include_dependency_alerts {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Turn on code scanning alerts, Dependabot alerts or both.",
        ));
    }
    let decision = db::repository_allowed(repo)
        .map_err(|error| api_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    if !decision.allowed {
        return Err(api_error(StatusCode::FORBIDDEN, decision.reason));
    }

    let _working = patchhive_product_core::activity::begin("vuln-triage", Some(repo));
    let result = build_scan_result(
        &state,
        repo,
        request.include_code_scanning,
        request.include_dependency_alerts,
    )
    .await;

    let result = match result {
        Ok(result) => result,
        Err(err) => return Err(api_error(StatusCode::BAD_GATEWAY, err)),
    };

    db::save_scan(&result)
        .map_err(|err| api_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    Ok(Json(result))
}

pub fn api_error(status: StatusCode, error: impl Into<String>) -> ApiError {
    (status, Json(json!({ "error": error.into() })))
}
