use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use patchhive_product_core::contract;
use patchhive_product_core::history::{flagged, HistoryResult, Rows};
use patchhive_product_core::startup::count_errors;
use serde_json::json;

use crate::{
    auth::{
        auth_enabled, generate_and_save_key, generate_and_save_service_token,
        rotate_and_save_service_token, service_auth_enabled,
        service_token_generation_allowed_from_peer, service_token_rotation_allowed_from_peer,
        verify_token,
    },
    db, github,
    models::{compute_trend, FlakeScanResult, HistoryItem, ScanRequest},
    state::AppState,
    STARTUP_CHECKS,
};

use super::analysis::build_scan_result;

type ApiError = (StatusCode, Json<serde_json::Value>);
type JsonResult<T> = Result<Json<T>, ApiError>;

#[derive(serde::Deserialize)]
pub struct LoginBody {
    api_key: String,
}

pub async fn capabilities() -> Json<contract::ProductCapabilities> {
    Json(contract::capabilities(
        "flake-sting",
        "FlakeSting",
        env!("CARGO_PKG_VERSION"),
        vec![contract::action(
            "scan_github_actions",
            "Scan GitHub Actions",
            "POST",
            "/scan/github/actions",
            "Detect flaky workflow and test behavior from GitHub Actions history.",
            true,
            contract::ActionSafety::automatic(contract::ActionEffect::WritesLocalState),
        )
        .credential_requirements(["github:actions:read"])],
        vec![
            contract::link("overview", "Overview", "/overview"),
            contract::link("history", "History", "/history"),
        ],
    ))
}

pub async fn runs() -> HistoryResult<Json<contract::ProductRunsResponse>> {
    Ok(Json(contract::runs_from_history(
        "flake-sting",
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
    let errors = STARTUP_CHECKS
        .get()
        .map(|checks| count_errors(checks))
        .unwrap_or(0);
    // Without an answer the counts are null, not zero.
    let counts = db::overview_counts().ok();
    let db_ok = counts.is_some() && db::health_check();
    let github_verified = STARTUP_CHECKS
        .get()
        .map(|checks| patchhive_product_core::github_permissions::github_token_verified(checks))
        .unwrap_or(false);

    Json(json!({
        "status": if errors > 0 || !db_ok { "degraded" } else { "ok" },
        "version": env!("CARGO_PKG_VERSION"),
        "product": "FlakeSting by PatchHive",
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
        "flaky_signal_count": counts.as_ref().map(|counts| counts.flaky_signals),
        "quarantine_candidate_count": counts.as_ref().map(|counts| counts.quarantine_candidates),
        "mode": "github-actions-flake-detection",
    }))
}

pub async fn startup_checks_route() -> Json<serde_json::Value> {
    Json(
        json!({"checks": patchhive_product_core::opt_out_list::with_current_state(
            STARTUP_CHECKS.get().cloned().unwrap_or_default(),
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

pub async fn history_detail(Path(id): Path<String>) -> JsonResult<FlakeScanResult> {
    db::get_scan(&id)?
        .map(Json)
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "FlakeSting scan not found"))
}

pub async fn scan_github_actions(
    State(state): State<AppState>,
    Json(request): Json<ScanRequest>,
) -> JsonResult<FlakeScanResult> {
    let repo = request.repo.trim();
    if !valid_repo(repo) {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Repository must be in owner/name format.",
        ));
    }
    let decision = db::repository_allowed(repo)
        .map_err(|error| api_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    if !decision.allowed {
        return Err(api_error(StatusCode::FORBIDDEN, decision.reason));
    }

    let lookback_runs = request.lookback_runs.clamp(5, 40);
    let branch = request.branch.trim().to_string();
    let workflow_name = request.workflow_name.trim().to_string();

    let runs = github::fetch_workflow_runs(
        &state.http,
        repo,
        if branch.is_empty() {
            None
        } else {
            Some(branch.as_str())
        },
        lookback_runs,
    )
    .await
    .map_err(|err| api_error(StatusCode::BAD_GATEWAY, err.to_string()))?;

    let mut result = build_scan_result(
        &state,
        repo.to_string(),
        branch,
        workflow_name,
        lookback_runs,
        runs,
    )
    .await
    .map_err(|err| api_error(StatusCode::BAD_GATEWAY, err.to_string()))?;

    result.trend = db::latest_comparable_scan(&result.repo, &result.branch, &result.workflow_name)
        .and_then(|previous| compute_trend(&result, Some(&previous)));
    db::save_scan(&result)
        .map_err(|err| api_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    Ok(Json(result))
}

fn api_error(status: StatusCode, error: impl Into<String>) -> ApiError {
    (status, Json(json!({ "error": error.into() })))
}

fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(owner), Some(name), None) if !owner.trim().is_empty() && !name.trim().is_empty()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_denied_repository_is_left_alone() {
        let path = std::env::temp_dir().join(format!("flake-sting-{}.db", uuid::Uuid::new_v4()));
        std::env::set_var("FLAKE_STING_DB_PATH", &path);
        db::init_db().unwrap();
        patchhive_product_core::repo_policy::record_listing(
            &rusqlite::Connection::open(&path).unwrap(),
            "acme/denied",
            "denylist",
            "test",
        )
        .unwrap();

        let request = serde_json::from_value(json!({"repo": "acme/denied"})).unwrap();
        let (status, _) = scan_github_actions(State(AppState::new()), Json(request))
            .await
            .unwrap_err();
        assert_eq!(status, StatusCode::FORBIDDEN);
        let _ = std::fs::remove_file(path);
    }
}
