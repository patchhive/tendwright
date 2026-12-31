use std::{collections::HashMap, env, time::Duration};

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use patchhive_product_core::smoke_manifest::SmokeTier;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{spawn, time::sleep};

use crate::{
    bootstrap_authority, db,
    models::{
        now_rfc3339, ok, FirstStackSetupResponse, FleetLaunchJobState, FleetLaunchMode,
        FleetLaunchPhase, FleetLaunchStepState, Observation, ProductRuntimeItem,
        SetupFleetLaunchJob, SetupFleetLaunchStep, SetupLauncherProductStatus, SetupLauncherStatus,
        SetupProductCredentialRequirements, SetupProductLogsResponse, SetupProductStatus,
    },
    state::{product_catalog, AppState},
};

use super::overview::build_runtime_products;
use super::provision::provision_service_token_for_product;
use super::{api_error, fetch_product_auth_status, resolve_api_url, ProductStoredAuth};

type BoxedApiError = Box<(StatusCode, Json<crate::models::ApiEnvelope<Value>>)>;

#[derive(Debug, Clone, Deserialize, Serialize)]
struct LauncherStackStatusBody {
    launcher_available: bool,
    message: String,
    repo_root: String,
    docker_available: bool,
    docker_compose_available: bool,
    #[serde(default)]
    image_mode: String,
    #[serde(default)]
    image_tag: String,
    #[serde(default)]
    image_pull_policy: String,
    products: Vec<SetupLauncherProductStatus>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct LauncherActionBody {
    ok: bool,
    actions: Vec<String>,
    #[serde(default)]
    started_products: Vec<String>,
    products: Vec<SetupLauncherProductStatus>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct LauncherRequirementsBody {
    stack_id: String,
    products: Vec<SetupProductCredentialRequirements>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct LauncherEnvWriteBody {
    ok: bool,
    actions: Vec<String>,
    product: SetupProductCredentialRequirements,
}

#[derive(Debug, Clone, Serialize)]
struct LauncherStartRequest<'a> {
    suite_bootstrap_secret: &'a str,
    products: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct LauncherStopRequest {
    remove: bool,
}

#[derive(Debug, Clone, Serialize)]
struct LauncherProductActionRequest<'a> {
    suite_bootstrap_secret: &'a str,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SetupProductEnvRequest {
    #[serde(default)]
    pub values: HashMap<String, String>,
    #[serde(default)]
    pub restart: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubTokenValidationRequest {
    pub token: String,
    #[serde(default)]
    pub expected_user: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubTokenValidationResponse {
    pub ok: bool,
    pub login: String,
    pub user_matches: bool,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProductLogsQuery {
    pub tail: Option<u16>,
}

#[derive(Debug, Clone)]
struct LauncherSnapshot {
    status: SetupLauncherStatus,
    products: HashMap<String, SetupLauncherProductStatus>,
}

#[derive(Debug, Clone)]
struct LauncherRequirementsSnapshot {
    products: HashMap<String, SetupProductCredentialRequirements>,
}

pub(super) async fn first_stack_status(
    State(state): State<AppState>,
) -> Json<crate::models::ApiEnvelope<FirstStackSetupResponse>> {
    Json(ok(build_first_stack_response(&state, Vec::new()).await))
}

pub(super) async fn start_first_stack(
    State(state): State<AppState>,
) -> Result<
    Json<crate::models::ApiEnvelope<FirstStackSetupResponse>>,
    (StatusCode, Json<crate::models::ApiEnvelope<Value>>),
> {
    if crate::runtime_topology()
        == patchhive_product_core::hivecore_kernel::DeploymentTopology::UnifiedInProcess
    {
        return Ok(Json(ok(build_first_stack_response(
            &state,
            vec!["The unified backend already owns the mounted product engines; no per-product launcher action was needed.".into()],
        )
        .await)));
    }
    let mut actions = Vec::new();
    prepare_first_stack_for_verification(&state, &mut actions).await?;

    Ok(Json(ok(build_first_stack_response(&state, actions).await)))
}

pub(super) async fn pair_first_stack(
    State(state): State<AppState>,
) -> Json<crate::models::ApiEnvelope<FirstStackSetupResponse>> {
    let mut actions = Vec::new();
    let authority = bootstrap_authority::current();
    match authority.secret() {
        Some(secret) => auto_pair_first_stack(&state, secret, &mut actions).await,
        None => actions.push(format!(
            "Suite bootstrap authority is not ready: {}",
            authority
                .state
                .reason()
                .unwrap_or("authority state is unavailable")
        )),
    }

    Json(ok(build_first_stack_response(&state, actions).await))
}

pub(super) async fn stop_first_stack(
    State(state): State<AppState>,
) -> Result<
    Json<crate::models::ApiEnvelope<FirstStackSetupResponse>>,
    (StatusCode, Json<crate::models::ApiEnvelope<Value>>),
> {
    refuse_unified_product_lifecycle().map_err(|error| *error)?;
    let launcher_base_url = launcher_base_url();
    let launcher = stop_launcher_stack(&state, &launcher_base_url).await?;
    Ok(Json(ok(build_first_stack_response(
        &state,
        launcher.actions,
    )
    .await)))
}

pub(super) async fn start_ready_fleet(
    State(state): State<AppState>,
) -> Result<
    Json<crate::models::ApiEnvelope<FirstStackSetupResponse>>,
    (StatusCode, Json<crate::models::ApiEnvelope<Value>>),
> {
    if crate::runtime_topology()
        == patchhive_product_core::hivecore_kernel::DeploymentTopology::UnifiedInProcess
    {
        return Ok(Json(ok(build_first_stack_response(
            &state,
            vec!["Enabled product engines are already mounted in the unified backend.".into()],
        )
        .await)));
    }
    let mut actions = Vec::new();
    queue_fleet_launch(&state, FleetLaunchMode::StartReady, &mut actions).await?;
    Ok(Json(ok(build_first_stack_response(&state, actions).await)))
}

pub(super) async fn start_all_fleet(
    State(state): State<AppState>,
) -> Result<
    Json<crate::models::ApiEnvelope<FirstStackSetupResponse>>,
    (StatusCode, Json<crate::models::ApiEnvelope<Value>>),
> {
    if crate::runtime_topology()
        == patchhive_product_core::hivecore_kernel::DeploymentTopology::UnifiedInProcess
    {
        return Ok(Json(ok(build_first_stack_response(
            &state,
            vec!["PATCHHIVE_PRODUCTS controls in-process enablement; per-product launcher jobs are retired in unified mode.".into()],
        )
        .await)));
    }
    let mut actions = Vec::new();
    queue_fleet_launch(&state, FleetLaunchMode::StartAll, &mut actions).await?;
    Ok(Json(ok(build_first_stack_response(&state, actions).await)))
}

pub(super) async fn start_setup_product(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<
    Json<crate::models::ApiEnvelope<FirstStackSetupResponse>>,
    (StatusCode, Json<crate::models::ApiEnvelope<Value>>),
> {
    refuse_unified_product_lifecycle().map_err(|error| *error)?;
    if let Some(error) = launcher_product_slug_error(&slug) {
        return Err(error);
    }
    let secret = require_suite_bootstrap_secret().map_err(suite_bootstrap_api_error)?;
    let launcher = run_launcher_product_action(&state, &slug, "start", Some(&secret)).await?;
    let mut actions = launcher.actions;
    if !launcher.started_products.is_empty() {
        let started = launcher
            .started_products
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        wait_for_products(&state, &started, &mut actions).await;
        auto_pair_products(&state, &secret, &started, &mut actions).await;
    }
    Ok(Json(ok(build_first_stack_response(&state, actions).await)))
}

pub(super) async fn stop_setup_product(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<
    Json<crate::models::ApiEnvelope<FirstStackSetupResponse>>,
    (StatusCode, Json<crate::models::ApiEnvelope<Value>>),
> {
    refuse_unified_product_lifecycle().map_err(|error| *error)?;
    if let Some(error) = launcher_product_slug_error(&slug) {
        return Err(error);
    }
    let launcher = run_launcher_product_action(&state, &slug, "stop", None).await?;
    Ok(Json(ok(build_first_stack_response(
        &state,
        launcher.actions,
    )
    .await)))
}

pub(super) async fn restart_setup_product(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<
    Json<crate::models::ApiEnvelope<FirstStackSetupResponse>>,
    (StatusCode, Json<crate::models::ApiEnvelope<Value>>),
> {
    refuse_unified_product_lifecycle().map_err(|error| *error)?;
    if let Some(error) = launcher_product_slug_error(&slug) {
        return Err(error);
    }
    let secret = require_suite_bootstrap_secret().map_err(suite_bootstrap_api_error)?;
    let launcher = run_launcher_product_action(&state, &slug, "restart", Some(&secret)).await?;
    let mut actions = launcher.actions;
    if !launcher.started_products.is_empty() {
        let started = launcher
            .started_products
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        wait_for_products(&state, &started, &mut actions).await;
        auto_pair_products(&state, &secret, &started, &mut actions).await;
    }
    Ok(Json(ok(build_first_stack_response(&state, actions).await)))
}

pub(super) async fn setup_product_logs(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(query): Query<ProductLogsQuery>,
) -> Result<
    Json<crate::models::ApiEnvelope<SetupProductLogsResponse>>,
    (StatusCode, Json<crate::models::ApiEnvelope<Value>>),
> {
    refuse_unified_product_lifecycle().map_err(|error| *error)?;
    if let Some(error) = launcher_product_slug_error(&slug) {
        return Err(error);
    }
    let tail = query.tail.unwrap_or(120).clamp(20, 500);
    let url = format!(
        "{}/products/{}/logs?tail={}",
        launcher_base_url().trim_end_matches('/'),
        slug,
        tail
    );
    let response = launcher_request(state.client.get(url))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|_| {
            api_error(
                StatusCode::BAD_GATEWAY,
                "launcher_unavailable",
                "HiveCore could not reach patchhive-launcher to read product logs.",
            )
        })?;

    if !response.status().is_success() {
        return Err(
            launcher_rejected(response, "patchhive-launcher could not read product logs.").await,
        );
    }

    let body = response
        .json::<SetupProductLogsResponse>()
        .await
        .map_err(|_| {
            api_error(
                StatusCode::BAD_GATEWAY,
                "launcher_invalid_response",
                "HiveCore could not parse the launcher logs response.",
            )
        })?;

    Ok(Json(ok(body)))
}

fn refuse_unified_product_lifecycle() -> Result<(), BoxedApiError> {
    if crate::runtime_topology()
        == patchhive_product_core::hivecore_kernel::DeploymentTopology::UnifiedInProcess
    {
        return Err(Box::new(api_error(
            StatusCode::CONFLICT,
            "per_product_launcher_retired",
            "Per-product container lifecycle is retired in unified mode. Configure PATCHHIVE_PRODUCTS and restart the single backend process to change mounted engines.",
        )));
    }
    Ok(())
}

pub(super) async fn save_setup_product_env(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Json(body): Json<SetupProductEnvRequest>,
) -> Result<
    Json<crate::models::ApiEnvelope<FirstStackSetupResponse>>,
    (StatusCode, Json<crate::models::ApiEnvelope<Value>>),
> {
    if let Some(error) = launcher_product_slug_error(&slug) {
        return Err(error);
    }
    if body.values.is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "missing_setup_credentials",
            "Provide at least one setup credential value to save.",
        ));
    }

    let launcher = write_launcher_product_env(&state, &slug, &body.values).await?;
    let mut actions = launcher.actions;
    if body.restart {
        let secret = require_suite_bootstrap_secret().map_err(suite_bootstrap_api_error)?;
        let restarted =
            run_launcher_product_action(&state, &slug, "restart", Some(&secret)).await?;
        actions.extend(restarted.actions);
        if !restarted.started_products.is_empty() {
            let started = restarted
                .started_products
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>();
            wait_for_products(&state, &started, &mut actions).await;
            auto_pair_products(&state, &secret, &started, &mut actions).await;
        }
    }

    Ok(Json(ok(build_first_stack_response(&state, actions).await)))
}

pub(super) async fn validate_github_token(
    State(state): State<AppState>,
    Json(body): Json<GitHubTokenValidationRequest>,
) -> Result<
    Json<crate::models::ApiEnvelope<GitHubTokenValidationResponse>>,
    (StatusCode, Json<crate::models::ApiEnvelope<Value>>),
> {
    let token = body.token.trim();
    if token.is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "missing_github_token",
            "Provide a GitHub token to validate.",
        ));
    }

    let response = state
        .client
        .get(format!(
            "{}/user",
            patchhive_product_core::github_api::github_api_base()
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("User-Agent", "hive-core/0.1")
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|_| {
            api_error(
                StatusCode::BAD_GATEWAY,
                "github_unreachable",
                "HiveCore could not reach GitHub to validate the token.",
            )
        })?;

    if response.status() == StatusCode::UNAUTHORIZED {
        return Ok(Json(ok(GitHubTokenValidationResponse {
            ok: false,
            login: String::new(),
            user_matches: false,
            message: "GitHub rejected this token as invalid or expired.".into(),
        })));
    }

    if !response.status().is_success() {
        return Ok(Json(ok(GitHubTokenValidationResponse {
            ok: false,
            login: String::new(),
            user_matches: false,
            message: format!(
                "GitHub returned HTTP {} while validating the token.",
                response.status()
            ),
        })));
    }

    let payload = response.json::<Value>().await.unwrap_or_default();
    let login = payload
        .get("login")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let expected = body
        .expected_user
        .unwrap_or_default()
        .trim()
        .trim_start_matches('@')
        .to_string();
    let user_matches = expected.is_empty() || expected.eq_ignore_ascii_case(&login);
    let message = if user_matches {
        format!("GitHub token is valid and authenticates as @{login}.")
    } else {
        format!("GitHub token is valid as @{login}, but the expected username was @{expected}.")
    };

    Ok(Json(ok(GitHubTokenValidationResponse {
        ok: true,
        login,
        user_matches,
        message,
    })))
}

pub(super) async fn build_first_stack_response(
    state: &AppState,
    actions: Vec<String>,
) -> FirstStackSetupResponse {
    let runtimes = build_runtime_products(state).await;
    let launcher = fetch_launcher_snapshot(state)
        .await
        .unwrap_or_else(|message| LauncherSnapshot {
            status: SetupLauncherStatus {
                available: false,
                message,
                repo_root: String::new(),
                docker_available: false,
                docker_compose_available: false,
                image_mode: String::new(),
                image_tag: String::new(),
                image_pull_policy: String::new(),
            },
            products: HashMap::new(),
        });
    // Keep the failure rather than flattening it into an empty map. An empty
    // requirements list and an unanswerable one look identical downstream, and only
    // one of them means the operator has nothing left to configure.
    let (requirements, requirements_error) = match fetch_launcher_requirements(state).await {
        Ok(snapshot) => (snapshot, String::new()),
        Err(error) => (
            LauncherRequirementsSnapshot {
                products: HashMap::new(),
            },
            error,
        ),
    };
    let requirements_known = requirements_error.is_empty();

    let mut products = Vec::new();
    for runtime in runtimes {
        let (auth_status, auth_status_error) =
            match fetch_product_auth_status(&state.client, &runtime.api_url).await {
                Ok(status) => (Some(status), String::new()),
                Err(message) => (None, message),
            };
        let needs_pair = !runtime.service_token_configured
            || runtime.legacy_api_key_configured
            || stored_service_token_cannot_read_runs(&runtime);
        let pairing_ready = needs_pair
            && runtime.slug != "hive-core"
            && runtime.enabled
            && matches!(runtime.status.as_str(), "online" | "degraded")
            && auth_status
                .as_ref()
                .map(|status| {
                    status.service_auth_supported
                        && (status.suite_bootstrap_enabled || !status.auth_enabled)
                })
                .unwrap_or(false);

        products.push(SetupProductStatus {
            credentials: requirements
                .products
                .get(&runtime.slug)
                .map(|item| item.requirements.clone())
                .unwrap_or_default(),
            credentials_known: requirements_known,
            launcher: launcher.products.get(&runtime.slug).cloned(),
            runtime,
            auth_status,
            auth_status_error,
            pairing_ready,
        });
    }

    let (latest_fleet_launch, fleet_launch_history) = match db::fleet_launch_jobs(20) {
        Ok(jobs) => {
            let latest = jobs
                .first()
                .cloned()
                .map(Observation::observed)
                .unwrap_or_else(|| {
                    Observation::not_observed("No fleet launch has been requested yet.")
                });
            (latest, Observation::observed(jobs))
        }
        Err(error) => {
            let reason = format!("Could not read durable fleet-launch state: {error}");
            (
                Observation::failed(reason.clone()),
                Observation::failed(reason),
            )
        }
    };

    FirstStackSetupResponse {
        stack_id: "first-stack".into(),
        launcher: launcher.status,
        requirements_known,
        requirements_error,
        suite_bootstrap_authority: bootstrap_authority::current().state,
        latest_smoke: db::latest_first_stack_smoke_run(),
        latest_fleet_launch,
        fleet_launch_history,
        actions,
        products,
    }
}

async fn queue_fleet_launch(
    state: &AppState,
    mode: FleetLaunchMode,
    actions: &mut Vec<String>,
) -> Result<(), (StatusCode, Json<crate::models::ApiEnvelope<Value>>)> {
    let secret = require_suite_bootstrap_secret().map_err(suite_bootstrap_api_error)?;
    let launcher = fetch_launcher_snapshot(state)
        .await
        .map_err(|message| api_error(StatusCode::BAD_GATEWAY, "launcher_unavailable", message))?;
    let runtimes = build_runtime_products(state).await;

    let mut requested_products = Vec::new();
    let mut products_to_start = Vec::new();
    let mut skipped_products = Vec::new();
    let mut steps = Vec::new();
    let mut blocked_count = 0usize;
    let mut running_count = 0usize;

    for runtime in runtimes
        .into_iter()
        .filter(|runtime| runtime.slug != "hive-core" && runtime.enabled)
    {
        let Some(launcher_product) = launcher.products.get(&runtime.slug) else {
            continue;
        };
        requested_products.push(runtime.slug.clone());

        if launcher_product_running(&runtime, launcher_product) {
            running_count += 1;
            skipped_products.push(runtime.slug.clone());
            steps.push(SetupFleetLaunchStep {
                slug: runtime.slug,
                title: runtime.title,
                lifecycle: FleetLaunchStepState::Skipped {
                    finished_at: now_rfc3339(),
                    reason: "already_running".into(),
                },
                message: "Already running, so HiveCore left this product alone.".into(),
            });
            continue;
        }

        if !launcher_product.start_ready {
            let message = if launcher_product.start_blockers.is_empty() {
                "Launcher preflight is still gated.".into()
            } else {
                launcher_product.start_blockers.join(" ")
            };
            if mode == FleetLaunchMode::StartAll {
                blocked_count += 1;
            } else {
                skipped_products.push(runtime.slug.clone());
            }
            steps.push(SetupFleetLaunchStep {
                slug: runtime.slug,
                title: runtime.title,
                lifecycle: if mode == FleetLaunchMode::StartAll {
                    FleetLaunchStepState::Blocked {
                        finished_at: now_rfc3339(),
                        reason: "preflight_blocked".into(),
                    }
                } else {
                    FleetLaunchStepState::Skipped {
                        finished_at: now_rfc3339(),
                        reason: "preflight_not_ready".into(),
                    }
                },
                message,
            });
            continue;
        }

        products_to_start.push(runtime.slug.clone());
        steps.push(SetupFleetLaunchStep {
            slug: runtime.slug,
            title: runtime.title,
            lifecycle: FleetLaunchStepState::Queued {
                phase: FleetLaunchPhase::Launch,
            },
            message: launch_queue_message(launcher_product),
        });
    }

    if requested_products.is_empty() {
        actions
            .push("HiveCore has no enabled managed products selected for fleet launch yet.".into());
        return Ok(());
    }

    let started_at = now_rfc3339();
    let lifecycle = if blocked_count > 0 {
        FleetLaunchJobState::Blocked {
            finished_at: started_at.clone(),
            blocked: blocked_count as u32,
        }
    } else if products_to_start.is_empty() {
        FleetLaunchJobState::NoOp {
            finished_at: started_at.clone(),
            skipped: skipped_products.len() as u32,
        }
    } else {
        FleetLaunchJobState::Queued {
            queued_at: started_at.clone(),
            lease_expires_at: fleet_job_lease_until(),
        }
    };
    let summary = if blocked_count > 0 {
        format!(
            "Full fleet launch is gated: {blocked_count} stopped product(s) still need preflight fixes."
        )
    } else if products_to_start.is_empty() {
        "All enabled managed products already look running. HiveCore did not need to launch anything."
            .to_string()
    } else {
        format!(
            "HiveCore queued {} product(s) for {} launch. {running_count} already looked running.",
            products_to_start.len(),
            mode.label(),
        )
    };

    let job = SetupFleetLaunchJob {
        id: format!("fleet_{}", uuid::Uuid::now_v7()),
        mode,
        lifecycle,
        summary,
        created_at: started_at.clone(),
        updated_at: started_at,
        requested_products,
        started_products: Vec::new(),
        skipped_products,
        actions: Vec::new(),
        steps,
    };
    match db::insert_fleet_launch_job(&job).map_err(|error| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "fleet_launch_persist_failed",
            format!("HiveCore could not persist the fleet launch: {error}"),
        )
    })? {
        db::FleetLaunchInsertOutcome::Inserted => {}
        db::FleetLaunchInsertOutcome::Active(active) => {
            actions.push(format!(
                "Fleet launch {} is already active; HiveCore did not queue another.",
                active.id
            ));
            return Ok(());
        }
    }

    if matches!(job.lifecycle, FleetLaunchJobState::Blocked { .. }) {
        actions.push(
            "HiveCore recorded the blocked fleet plan so you can see the exact gated products."
                .into(),
        );
        return Ok(());
    }
    if products_to_start.is_empty() {
        actions.push("Everything already looked running, so HiveCore skipped fleet launch.".into());
        return Ok(());
    }

    actions.push(format!(
        "HiveCore queued a background {} launch for {} product(s).",
        mode.label(),
        products_to_start.len()
    ));

    let state_clone = state.clone();
    let job_id = job.id;
    spawn(async move {
        run_fleet_launch_job(state_clone, job_id, secret, products_to_start).await;
    });

    Ok(())
}

async fn run_fleet_launch_job(
    state: AppState,
    job_id: String,
    secret: String,
    products: Vec<String>,
) {
    let run_started_at = now_rfc3339();
    if !persist_fleet_launch_update(&job_id, |job| {
        job.lifecycle = FleetLaunchJobState::Running {
            started_at: run_started_at,
            lease_expires_at: fleet_job_lease_until(),
        };
        job.summary = format!(
            "HiveCore is launching {} product(s) in the background.",
            products.len()
        );
    }) {
        return;
    }

    for slug in products {
        let Some(definition) = product_catalog()
            .iter()
            .find(|product| product.slug == slug)
        else {
            let finished_at = now_rfc3339();
            persist_fleet_launch_update(&job_id, |job| {
                if let Some(step) = job.steps.iter_mut().find(|step| step.slug == slug) {
                    step.lifecycle = FleetLaunchStepState::Failed {
                        finished_at,
                        reason: "product_missing_from_registry".into(),
                    };
                    step.message = "The product disappeared from the canonical registry.".into();
                }
            });
            continue;
        };
        let start_at = now_rfc3339();
        if !persist_fleet_launch_update(&job_id, |job| {
            if let Some(step) = job.steps.iter_mut().find(|step| step.slug == slug) {
                step.lifecycle = FleetLaunchStepState::Running {
                    phase: FleetLaunchPhase::Launch,
                    started_at: start_at.clone(),
                };
                step.message = format!(
                    "HiveCore handed {} to patchhive-launcher.",
                    definition.title
                );
            }
        }) {
            return;
        }

        let launcher_result =
            run_launcher_product_action(&state, &slug, "start", Some(&secret)).await;
        match launcher_result {
            Ok(response) => {
                let mut job_actions = response.actions.clone();
                if !persist_fleet_launch_update(&job_id, |job| {
                    job.actions.extend(response.actions.clone());
                    if !job.started_products.iter().any(|item| item == &slug) {
                        job.started_products.push(slug.clone());
                    }
                    if let Some(step) = job.steps.iter_mut().find(|step| step.slug == slug) {
                        step.lifecycle = FleetLaunchStepState::Running {
                            phase: FleetLaunchPhase::Health,
                            started_at: start_at.clone(),
                        };
                        step.message =
                            "Launcher start returned; HiveCore is waiting for /health.".into();
                    }
                }) {
                    return;
                }

                let (health_ok, health_message) = wait_for_product_slug(&state, &slug).await;
                job_actions.push(health_message);

                if !persist_fleet_launch_update(&job_id, |job| {
                    if let Some(step) = job.steps.iter_mut().find(|step| step.slug == slug) {
                        step.lifecycle = FleetLaunchStepState::Running {
                            phase: FleetLaunchPhase::Pair,
                            started_at: start_at.clone(),
                        };
                        step.message =
                            "Health observation finished; HiveCore is reviewing pairing.".into();
                    }
                }) {
                    return;
                }
                let mut pair_actions = Vec::new();
                auto_pair_products(&state, &secret, &[slug.as_str()], &mut pair_actions).await;
                let pair_note = pair_actions
                    .last()
                    .cloned()
                    .unwrap_or_else(|| "No pairing note recorded.".into());

                if !persist_fleet_launch_update(&job_id, |job| {
                    job.actions.extend(job_actions.clone());
                    job.actions.extend(pair_actions.clone());
                    if let Some(step) = job.steps.iter_mut().find(|step| step.slug == slug) {
                        let finished_at = now_rfc3339();
                        step.lifecycle = if health_ok {
                            FleetLaunchStepState::Ready { finished_at }
                        } else {
                            FleetLaunchStepState::Attention {
                                finished_at,
                                reason: "health_timeout".into(),
                            }
                        };
                        step.message = if health_ok {
                            format!("Healthy and reviewed for pairing. {pair_note}")
                        } else {
                            format!(
                                "Launcher started the container, but health timed out. {pair_note}"
                            )
                        };
                    }
                }) {
                    return;
                }
            }
            Err((_status, body)) => {
                let error = body
                    .0
                    .error
                    .as_ref()
                    .map(|error| error.message.clone())
                    .unwrap_or_else(|| format!("HiveCore could not start {}.", definition.title));
                if !persist_fleet_launch_update(&job_id, |job| {
                    job.actions.push(error.clone());
                    if let Some(step) = job.steps.iter_mut().find(|step| step.slug == slug) {
                        step.lifecycle = FleetLaunchStepState::Failed {
                            finished_at: now_rfc3339(),
                            reason: "launcher_rejected_start".into(),
                        };
                        step.message = error.clone();
                    }
                }) {
                    return;
                }
            }
        }
    }

    persist_fleet_launch_update(&job_id, |job| {
        let mut ready = 0_u32;
        let mut attention = 0_u32;
        let mut failed = 0_u32;
        let mut skipped = 0_u32;
        for step in &job.steps {
            match &step.lifecycle {
                FleetLaunchStepState::Ready { .. } => ready += 1,
                FleetLaunchStepState::Attention { .. } => attention += 1,
                FleetLaunchStepState::Failed { .. } => failed += 1,
                FleetLaunchStepState::Skipped { .. } | FleetLaunchStepState::Blocked { .. } => {
                    skipped += 1
                }
                _ => {}
            }
        }
        let finished_at = now_rfc3339();
        job.lifecycle = if failed == 0 && attention == 0 {
            FleetLaunchJobState::Succeeded {
                finished_at,
                ready,
                skipped,
            }
        } else if ready == 0 && attention == 0 && failed > 0 {
            FleetLaunchJobState::Failed {
                finished_at,
                failed,
                skipped,
            }
        } else {
            FleetLaunchJobState::NeedsAttention {
                finished_at,
                ready,
                attention,
                failed,
                skipped,
            }
        };
        job.summary = format!(
            "Fleet launch finished: {ready} ready, {attention} with notes, {failed} failed, {skipped} skipped."
        );
    });
}

fn persist_fleet_launch_update<F>(job_id: &str, mutator: F) -> bool
where
    F: FnOnce(&mut SetupFleetLaunchJob),
{
    match db::update_fleet_launch_job(job_id, |job| {
        mutator(job);
        if let FleetLaunchJobState::Running {
            lease_expires_at, ..
        } = &mut job.lifecycle
        {
            *lease_expires_at = fleet_job_lease_until();
        }
    }) {
        Ok(Some(_)) => true,
        Ok(None) => {
            tracing::error!(job_id, "durable fleet-launch job disappeared");
            false
        }
        Err(error) => {
            tracing::error!(job_id, %error, "could not persist fleet-launch progress");
            false
        }
    }
}

fn fleet_job_lease_until() -> String {
    (chrono::Utc::now() + chrono::Duration::seconds(fleet_job_lease_seconds() as i64)).to_rfc3339()
}

fn fleet_job_lease_seconds() -> u64 {
    std::env::var("HIVE_CORE_FLEET_JOB_LEASE_SECONDS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(300)
        .clamp(60, 3_600)
}

fn launcher_product_running(
    runtime: &ProductRuntimeItem,
    launcher: &SetupLauncherProductStatus,
) -> bool {
    matches!(runtime.status.as_str(), "online" | "degraded")
        || launcher.compose_running
        || launcher.api_port_open
        || launcher.frontend_port_open
}

fn stored_service_token_cannot_read_runs(runtime: &ProductRuntimeItem) -> bool {
    if !runtime.service_token_configured
        || runtime.legacy_api_key_configured
        || runtime.health.runs.is_observed()
    {
        return false;
    }

    let error = runtime
        .health
        .runs
        .reason()
        .unwrap_or_default()
        .to_ascii_lowercase();
    error.contains("401")
        || error.contains("403")
        || error.contains("unauthorized")
        || error.contains("forbidden")
}

fn launch_phase_for_product(launcher: &SetupLauncherProductStatus) -> &'static str {
    if launcher.image_mode == "build" {
        "build"
    } else if launcher.image_status == "pull" {
        "pull"
    } else {
        "start"
    }
}

fn launch_queue_message(launcher: &SetupLauncherProductStatus) -> String {
    match launch_phase_for_product(launcher) {
        "build" => "Queued for local build and recreate.".into(),
        "pull" => format!(
            "Queued to pull {} images and start with tag {}.",
            launcher.image_source,
            if launcher.image_tag.is_empty() {
                "current"
            } else {
                launcher.image_tag.as_str()
            }
        ),
        _ => "Queued for launcher start.".into(),
    }
}

pub(super) async fn prepare_first_stack_for_verification(
    state: &AppState,
    actions: &mut Vec<String>,
) -> Result<(), (StatusCode, Json<crate::models::ApiEnvelope<Value>>)> {
    let secret = require_suite_bootstrap_secret().map_err(suite_bootstrap_api_error)?;
    let launcher_base_url = launcher_base_url();
    let products_to_start = downstream_products_to_start(state).await;
    if products_to_start.is_empty() {
        actions.push(
            "All first-stack downstream products already look reachable, so HiveCore skipped launcher start and moved straight to verification."
                .into(),
        );
    } else {
        let launcher =
            start_launcher_stack(state, &launcher_base_url, &secret, products_to_start).await?;
        actions.extend(launcher.actions);
    }

    wait_for_first_stack(state, actions).await;
    auto_pair_first_stack(state, &secret, actions).await;

    Ok(())
}

pub(super) async fn prepare_products_for_service_token_verification(
    state: &AppState,
    slugs: &[&str],
    actions: &mut Vec<String>,
) {
    let authority = bootstrap_authority::current();
    if let Some(secret) = authority.secret() {
        auto_pair_products(state, secret, slugs, actions).await;
    } else {
        actions.push(format!(
            "HiveCore skipped automatic pairing because suite bootstrap authority is not ready: {}",
            authority
                .state
                .reason()
                .unwrap_or("authority state is unavailable")
        ));
    }
}

fn launcher_base_url() -> String {
    env::var("PATCHHIVE_LAUNCHER_URL").unwrap_or_else(|_| "http://localhost:8210".into())
}

fn launcher_request(request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    match env::var("PATCHHIVE_LAUNCHER_API_KEY")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        Some(key) => request.header("X-API-Key", key),
        None => request,
    }
}

fn require_suite_bootstrap_secret() -> Result<String, crate::models::SuiteBootstrapAuthorityState> {
    bootstrap_authority::current().into_secret()
}

fn suite_bootstrap_api_error(
    state: crate::models::SuiteBootstrapAuthorityState,
) -> (StatusCode, Json<crate::models::ApiEnvelope<Value>>) {
    let message = state
        .reason()
        .unwrap_or("Suite bootstrap authority is unavailable.")
        .to_string();
    api_error(
        StatusCode::CONFLICT,
        "suite_bootstrap_authority_unavailable",
        message,
    )
}

async fn fetch_launcher_snapshot(state: &AppState) -> Result<LauncherSnapshot, String> {
    let url = format!("{}/stacks/first", launcher_base_url().trim_end_matches('/'));
    let response = launcher_request(state.client.get(url))
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .map_err(|err| format!("HiveCore could not reach patchhive-launcher: {err}"))?;

    if !response.status().is_success() {
        return Err(format!(
            "patchhive-launcher returned HTTP {} for /stacks/first.",
            response.status()
        ));
    }

    let body = response
        .json::<LauncherStackStatusBody>()
        .await
        .map_err(|err| format!("HiveCore could not parse patchhive-launcher status: {err}"))?;

    let products = body
        .products
        .into_iter()
        .map(|product| (product.slug.clone(), product))
        .collect();

    Ok(LauncherSnapshot {
        status: SetupLauncherStatus {
            available: body.launcher_available,
            message: body.message,
            repo_root: body.repo_root,
            docker_available: body.docker_available,
            docker_compose_available: body.docker_compose_available,
            image_mode: body.image_mode,
            image_tag: body.image_tag,
            image_pull_policy: body.image_pull_policy,
        },
        products,
    })
}

async fn fetch_launcher_requirements(
    state: &AppState,
) -> Result<LauncherRequirementsSnapshot, String> {
    let url = format!(
        "{}/setup/requirements",
        launcher_base_url().trim_end_matches('/')
    );
    let response = launcher_request(state.client.get(url))
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .map_err(|err| {
            format!("HiveCore could not reach patchhive-launcher requirements: {err}")
        })?;

    if !response.status().is_success() {
        return Err(format!(
            "patchhive-launcher returned HTTP {} for /setup/requirements.",
            response.status()
        ));
    }

    let body = response
        .json::<LauncherRequirementsBody>()
        .await
        .map_err(|err| format!("HiveCore could not parse launcher requirements: {err}"))?;
    let products = body
        .products
        .into_iter()
        .map(|product| (product.slug.clone(), product))
        .collect();

    Ok(LauncherRequirementsSnapshot { products })
}

async fn write_launcher_product_env(
    state: &AppState,
    slug: &str,
    values: &HashMap<String, String>,
) -> Result<LauncherEnvWriteBody, (StatusCode, Json<crate::models::ApiEnvelope<Value>>)> {
    let url = format!(
        "{}/setup/env/{}",
        launcher_base_url().trim_end_matches('/'),
        slug
    );
    let response = launcher_request(state.client.post(url))
        .json(&serde_json::json!({ "values": values }))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|_| {
            api_error(
                StatusCode::BAD_GATEWAY,
                "launcher_unavailable",
                format!("HiveCore could not reach patchhive-launcher to save setup credentials for {slug}."),
            )
        })?;

    if !response.status().is_success() {
        return Err(launcher_rejected(
            response,
            "patchhive-launcher could not save setup credentials.",
        )
        .await);
    }

    response.json::<LauncherEnvWriteBody>().await.map_err(|_| {
        api_error(
            StatusCode::BAD_GATEWAY,
            "launcher_invalid_response",
            "HiveCore could not parse the launcher setup credential response.",
        )
    })
}

async fn start_launcher_stack(
    state: &AppState,
    launcher_base_url: &str,
    secret: &str,
    products: Vec<String>,
) -> Result<LauncherActionBody, (StatusCode, Json<crate::models::ApiEnvelope<Value>>)> {
    let url = format!(
        "{}/stacks/first/start",
        launcher_base_url.trim_end_matches('/')
    );
    let response = launcher_request(state.client.post(url))
        .json(&LauncherStartRequest {
            suite_bootstrap_secret: secret,
            products,
        })
        .timeout(Duration::from_secs(180))
        .send()
        .await
        .map_err(|_| {
            api_error(
                StatusCode::BAD_GATEWAY,
                "launcher_unavailable",
                "HiveCore could not reach patchhive-launcher to start the first stack.",
            )
        })?;

    if !response.status().is_success() {
        let error = response
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "patchhive-launcher could not start the first stack.".into());
        return Err(api_error(
            StatusCode::BAD_GATEWAY,
            "launcher_rejected",
            error,
        ));
    }

    response.json::<LauncherActionBody>().await.map_err(|_| {
        api_error(
            StatusCode::BAD_GATEWAY,
            "launcher_invalid_response",
            "HiveCore could not parse the launcher start response.",
        )
    })
}

async fn run_launcher_product_action(
    state: &AppState,
    slug: &str,
    action: &str,
    suite_bootstrap_secret: Option<&str>,
) -> Result<LauncherActionBody, (StatusCode, Json<crate::models::ApiEnvelope<Value>>)> {
    let url = format!(
        "{}/products/{}/{}",
        launcher_base_url().trim_end_matches('/'),
        slug,
        action
    );
    let mut request = launcher_request(state.client.post(url)).timeout(Duration::from_secs(180));
    request = if let Some(secret) = suite_bootstrap_secret {
        request.json(&LauncherProductActionRequest {
            suite_bootstrap_secret: secret,
        })
    } else {
        request.json(&serde_json::json!({}))
    };

    let response = request.send().await.map_err(|_| {
        api_error(
            StatusCode::BAD_GATEWAY,
            "launcher_unavailable",
            format!("HiveCore could not reach patchhive-launcher to {action} {slug}."),
        )
    })?;

    if !response.status().is_success() {
        return Err(launcher_rejected(
            response,
            &format!("patchhive-launcher could not {action} {slug}."),
        )
        .await);
    }

    response.json::<LauncherActionBody>().await.map_err(|_| {
        api_error(
            StatusCode::BAD_GATEWAY,
            "launcher_invalid_response",
            format!("HiveCore could not parse the launcher {action} response."),
        )
    })
}

fn launcher_product_slug_error(
    slug: &str,
) -> Option<(StatusCode, Json<crate::models::ApiEnvelope<Value>>)> {
    if slug == "hive-core" {
        Some(api_error(
            StatusCode::BAD_REQUEST,
            "unsupported_setup_product",
            "HiveCore stays self-hosted. Launcher setup controls manage downstream PatchHive products.",
        ))
    } else if product_catalog().iter().any(|product| product.slug == slug) {
        None
    } else {
        Some(api_error(
            StatusCode::BAD_REQUEST,
            "unsupported_setup_product",
            "HiveCore setup controls only manage known launcher-backed PatchHive products.",
        ))
    }
}

async fn downstream_products_to_start(state: &AppState) -> Vec<String> {
    build_runtime_products(state)
        .await
        .into_iter()
        .filter(|item| item.slug != "hive-core")
        .filter(|item| item.enabled)
        .filter(|item| !matches!(item.status.as_str(), "online" | "degraded"))
        .map(|item| item.slug)
        .collect()
}

async fn stop_launcher_stack(
    state: &AppState,
    launcher_base_url: &str,
) -> Result<LauncherActionBody, (StatusCode, Json<crate::models::ApiEnvelope<Value>>)> {
    let url = format!(
        "{}/stacks/first/stop",
        launcher_base_url.trim_end_matches('/')
    );
    let response = launcher_request(state.client.post(url))
        .json(&LauncherStopRequest { remove: false })
        .timeout(Duration::from_secs(90))
        .send()
        .await
        .map_err(|_| {
            api_error(
                StatusCode::BAD_GATEWAY,
                "launcher_unavailable",
                "HiveCore could not reach patchhive-launcher to stop the first stack.",
            )
        })?;

    if !response.status().is_success() {
        let error = response
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "patchhive-launcher could not stop the first stack.".into());
        return Err(api_error(
            StatusCode::BAD_GATEWAY,
            "launcher_rejected",
            error,
        ));
    }

    response.json::<LauncherActionBody>().await.map_err(|_| {
        api_error(
            StatusCode::BAD_GATEWAY,
            "launcher_invalid_response",
            "HiveCore could not parse the launcher stop response.",
        )
    })
}

async fn launcher_rejected(
    response: reqwest::Response,
    fallback: &str,
) -> (StatusCode, Json<crate::models::ApiEnvelope<Value>>) {
    let error = response
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| fallback.into());
    api_error(StatusCode::BAD_GATEWAY, "launcher_rejected", error)
}

async fn wait_for_first_stack(state: &AppState, actions: &mut Vec<String>) {
    let slugs = first_stack_slugs();
    wait_for_products(state, &slugs, actions).await;
}

async fn wait_for_products(state: &AppState, slugs: &[&str], actions: &mut Vec<String>) {
    for slug in slugs {
        let (ok, message) = wait_for_product_slug(state, slug).await;
        let _ = ok;
        actions.push(message);
    }
}

async fn wait_for_product_slug(state: &AppState, slug: &str) -> (bool, String) {
    let overrides = db::product_overrides();
    let Some(definition) = product_catalog()
        .iter()
        .find(|product| product.slug == slug)
    else {
        return (
            false,
            format!("HiveCore could not find product metadata for {slug}."),
        );
    };
    let api_url = resolve_api_url(
        overrides.get(slug).map(|item| item.api_url.as_str()),
        definition,
    );
    let ok = wait_for_health(state, &api_url).await;
    let message = if ok {
        format!("{} responded at /health.", definition.title)
    } else {
        format!(
            "{} did not become healthy before HiveCore timed out waiting.",
            definition.title
        )
    };
    (ok, message)
}

async fn wait_for_health(state: &AppState, api_url: &str) -> bool {
    let health_url = format!("{}/health", api_url.trim_end_matches('/'));
    for _ in 0..20 {
        let response = state
            .client
            .get(&health_url)
            .timeout(Duration::from_secs(2))
            .send()
            .await;
        if matches!(response, Ok(ref res) if res.status().is_success()) {
            return true;
        }
        sleep(Duration::from_secs(2)).await;
    }
    false
}

async fn auto_pair_first_stack(state: &AppState, secret: &str, actions: &mut Vec<String>) {
    let slugs = first_stack_slugs();
    auto_pair_products(state, secret, &slugs, actions).await;
}

fn first_stack_slugs() -> Vec<&'static str> {
    product_catalog()
        .iter()
        .filter(|product| product.smoke.participates_in(SmokeTier::FirstStack))
        .map(|product| product.slug.as_str())
        .collect()
}

async fn auto_pair_products(
    state: &AppState,
    secret: &str,
    slugs: &[&str],
    actions: &mut Vec<String>,
) {
    let runtimes = build_runtime_products(state).await;
    let overrides = db::product_overrides();

    for slug in slugs {
        let Some(definition) = product_catalog()
            .iter()
            .find(|product| product.slug == *slug)
        else {
            continue;
        };
        let runtime = runtimes.iter().find(|item| item.slug == *slug);
        let override_item = overrides.get(*slug);

        let Some(runtime) = runtime else {
            actions.push(format!(
                "HiveCore could not find runtime metadata for {}.",
                definition.title
            ));
            continue;
        };

        if !runtime.enabled {
            actions.push(format!(
                "Skipped {} because it is disabled in HiveCore settings.",
                definition.title
            ));
            continue;
        }

        if !matches!(runtime.status.as_str(), "online" | "degraded") {
            actions.push(format!(
                "Skipped {} because it is not reachable yet.",
                definition.title
            ));
            continue;
        }

        if ProductStoredAuth::for_product(definition, override_item).in_process {
            actions.push(format!(
                "{} runs in the same server as HiveCore, so it needs no pairing.",
                definition.title
            ));
            continue;
        }

        let auth_status = match fetch_product_auth_status(&state.client, &runtime.api_url).await {
            Ok(status) => status,
            Err(message) => {
                actions.push(format!(
                    "Skipped {} pairing: {}.",
                    definition.title, message
                ));
                continue;
            }
        };

        let stale_stored_token = stored_service_token_cannot_read_runs(runtime);
        let needs_pair = !runtime.service_token_configured
            || runtime.legacy_api_key_configured
            || !auth_status.service_auth_enabled
            || auth_status.service_auth_legacy
            || auth_status.service_auth_expired
            || stale_stored_token;

        if !needs_pair {
            actions.push(format!(
                "HiveCore already has a healthy service token for {}.",
                definition.title
            ));
            continue;
        }

        if stale_stored_token {
            actions.push(format!(
                "HiveCore will rotate {} because the saved service token cannot read /runs.",
                definition.title
            ));
        }

        if auth_status.auth_enabled && !auth_status.suite_bootstrap_enabled {
            actions.push(format!(
                "{} does not advertise suite bootstrap in /auth/status, but HiveCore has the shared suite secret and will try the service-token endpoint directly.",
                definition.title
            ));
        }

        match provision_service_token_for_product(
            state,
            definition,
            override_item,
            "",
            "",
            Some(secret),
        )
        .await
        {
            Ok((_product, message)) => actions.push(message),
            Err((_status, body)) => {
                let message = body
                    .0
                    .error
                    .as_ref()
                    .map(|error| error.message.clone())
                    .unwrap_or_else(|| {
                        format!("HiveCore could not auto-pair {}.", definition.title)
                    });
                actions.push(message);
            }
        }
    }
}
