// routes.rs — HTTP route handlers

use anyhow::Result;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Response,
    Json,
};
use patchhive_product_core::contract;
use patchhive_product_core::history::{flagged, HistoryError, HistoryResult, Rows};
use serde_json::json;

use crate::models::{OverviewCounts, OverviewPayload};
use crate::state::AppState;

use super::scanning::{enrich_scan_record, run_scan_record};
use super::utils::{bad_request, clamp_params, internal_error, validate_scan_scope};

pub async fn capabilities() -> Json<contract::ProductCapabilities> {
    Json(contract::capabilities(
        "signal-hive",
        "SignalHive",
        env!("CARGO_PKG_VERSION"),
        vec![
            contract::action(
                "smoke_check",
                "Run smoke check",
                "POST",
                "/smoke",
                "Verify SignalHive is ready for HiveCore dispatch without running a live GitHub scan.",
                false,
                contract::ActionSafety::automatic(contract::ActionEffect::ReadOnly),
            ),
            contract::action(
                "scan",
                "Run signal scan",
                "POST",
                "/scan",
                "Surface maintenance signals for a direct repository target or repositories discovered from a bounded scope.",
                true,
                contract::ActionSafety::automatic(contract::ActionEffect::WritesLocalState),
            )
            .scheduleable(true)
            .target_selection_modes([
                contract::TargetSelectionMode::Direct,
                contract::TargetSelectionMode::Discovery,
            ])
            .credential_requirements(["github:repo:read", "github:issues:read", "github:code:read"]),
            contract::action(
                "run_schedule_now",
                "Run saved schedule",
                "POST",
                "/schedules/{name}/run",
                "Trigger a saved SignalHive scan schedule immediately.",
                true,
                contract::ActionSafety::automatic(contract::ActionEffect::WritesLocalState),
            )
            .scheduleable(true)
            .target_selection_modes([
                contract::TargetSelectionMode::Direct,
                contract::TargetSelectionMode::Discovery,
            ])
            .credential_requirements(["github:repo:read", "github:issues:read", "github:code:read"]),
        ],
        vec![
            contract::link("overview", "Overview", "/overview"),
            contract::link("history", "History", "/history"),
            contract::link("presets", "Presets", "/presets"),
            contract::link("schedules", "Schedules", "/schedules"),
        ],
    ))
}

pub async fn runs() -> HistoryResult<Json<contract::ProductRunsResponse>> {
    Ok(Json(contract::finished_runs_from_history(
        "signal-hive",
        crate::db::list_scans()?,
    )))
}

pub async fn overview() -> HistoryResult<Response> {
    let Rows {
        items: scans,
        unreadable,
    } = crate::db::list_scans()?;
    let counts = OverviewCounts {
        scans: scans.len() as u32,
        repositories: scans.iter().map(|scan| scan.total_repos).sum(),
        signals: scans.iter().map(|scan| scan.total_signals).sum(),
        warnings: scans.iter().map(|scan| scan.warning_count).sum(),
    };
    let overview = OverviewPayload {
        product: "SignalHive by PatchHive".into(),
        tagline: "Discover maintenance pressure before it becomes maintenance debt.".into(),
        counts,
        recent_scans: scans.into_iter().take(6).collect(),
    };
    Ok(flagged(unreadable, overview))
}

pub async fn smoke_check() -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)>
{
    let scans = crate::db::list_scans()?.items;
    Ok(Json(json!({
        "ok": true,
        "service": "signal-hive",
        "check": "smoke_check",
        "scan_count": scans.len(),
        "latest_scan_id": scans.first().map(|scan| scan.id.clone()),
        "message": "SignalHive accepted HiveCore service-token dispatch without running a live GitHub scan."
    })))
}

pub async fn scan(
    State(state): State<AppState>,
    Json(params): Json<crate::models::ScanParams>,
) -> Result<Json<crate::models::ScanRecord>, (StatusCode, Json<serde_json::Value>)> {
    let params = clamp_params(params);
    let (allowlist, denylist, opt_out) = crate::db::repo_list_sets().map_err(internal_error)?;
    validate_scan_scope(&params, !allowlist.is_empty()).map_err(bad_request)?;

    if let Some(repository) = params.direct_repository() {
        let decision = patchhive_product_core::scope_policy::repo_scope_decision(
            &repository,
            &allowlist,
            &denylist,
            &opt_out,
        );
        if !decision.is_allowed() {
            return Err((
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": format!(
                        "SignalHive repository policy blocks the direct target `{repository}`. Review allowlist, denylist, and opt-out controls before scanning it."
                    )
                })),
            ));
        }
    }

    let record = run_scan_record(&state, params, "operator", None)
        .await
        .map_err(internal_error)?;
    Ok(Json(record))
}

pub async fn history() -> HistoryResult<Response> {
    let scans = crate::db::list_scans()?;
    Ok(flagged(scans.unreadable, json!({ "scans": scans.items })))
}

pub async fn history_detail(
    Path(id): Path<String>,
) -> Result<Json<crate::models::ScanRecord>, (StatusCode, Json<serde_json::Value>)> {
    match crate::db::get_scan(&id).map_err(HistoryError::from)? {
        Some(mut scan) => {
            enrich_scan_record(&mut scan).map_err(internal_error)?;
            Ok(Json(scan))
        }
        None => Err((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Scan not found" })),
        )),
    }
}

pub async fn report(
    Path(id): Path<String>,
) -> Result<Json<crate::models::ScanReport>, (StatusCode, Json<serde_json::Value>)> {
    match crate::db::get_scan(&id).map_err(HistoryError::from)? {
        Some(mut scan) => {
            enrich_scan_record(&mut scan).map_err(internal_error)?;
            Ok(Json(super::scanning::build_scan_report(&scan)))
        }
        None => Err((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Scan not found" })),
        )),
    }
}

pub async fn timeline(
    Path(id): Path<String>,
) -> Result<Json<crate::models::ScanTimeline>, (StatusCode, Json<serde_json::Value>)> {
    match crate::db::scan_timeline(&id, 12).map_err(HistoryError::from)? {
        Some(timeline) => Ok(Json(timeline)),
        None => Err((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Scan not found" })),
        )),
    }
}
