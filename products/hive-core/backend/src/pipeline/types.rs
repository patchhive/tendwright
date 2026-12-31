use std::collections::HashMap;
use std::time::Duration;

use axum::{http::StatusCode, Json};
use patchhive_product_core::auth::SERVICE_TOKEN_HEADER;
use patchhive_product_core::contract;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::models::{error, ProductContractCheck, ProductOverride};

pub type HiveApiError = (StatusCode, Json<crate::models::ApiEnvelope<Value>>);

pub fn api_error(
    status: StatusCode,
    code: impl Into<String>,
    message: impl Into<String>,
) -> HiveApiError {
    (status, Json(error(code, message, false)))
}

/// HiveCore could not read what it saved. An empty list would say that there is nothing.
pub fn history_unavailable(error: impl std::fmt::Display) -> HiveApiError {
    api_error(
        StatusCode::SERVICE_UNAVAILABLE,
        patchhive_product_core::history::HISTORY_UNAVAILABLE,
        error.to_string(),
    )
}

#[derive(Deserialize)]
pub struct LoginBody {
    pub api_key: String,
}

#[derive(Deserialize)]
pub struct ProductHealthBody {
    pub status: Option<String>,
    pub version: Option<String>,
    pub config_errors: Option<u32>,
    pub db_ok: Option<bool>,
}

#[derive(Deserialize)]
pub struct StartupChecksBody {
    pub checks: Vec<patchhive_product_core::startup::StartupCheck>,
}

#[derive(Debug, Clone, Default)]
pub struct ProductStoredAuth {
    pub service_token: String,
    pub legacy_api_key: String,
    /// The product runs in this process, which made the token. There is nothing to pair.
    pub in_process: bool,
}

impl ProductStoredAuth {
    pub fn for_product(
        definition: &crate::state::ProductDefinition,
        override_item: Option<&ProductOverride>,
    ) -> Self {
        let uses_in_process_target = override_item
            .map(|item| item.api_url.trim().is_empty())
            .unwrap_or(true);
        if uses_in_process_target {
            if let Some(auth) = crate::in_process_product_auth(&definition.slug) {
                return match auth {
                    patchhive_product_core::peer_service::PeerServiceAuth::ServiceToken(token) => {
                        Self {
                            service_token: token,
                            in_process: true,
                            ..Self::default()
                        }
                    }
                    patchhive_product_core::peer_service::PeerServiceAuth::ApiKey(key) => Self {
                        legacy_api_key: key,
                        ..Self::default()
                    },
                };
            }
        }

        Self {
            service_token: override_item
                .map(|item| item.service_token.trim().to_string())
                .unwrap_or_default(),
            legacy_api_key: override_item
                .map(|item| item.legacy_api_key.trim().to_string())
                .unwrap_or_default(),
            in_process: false,
        }
    }

    pub fn service_token_configured(&self) -> bool {
        !self.service_token.is_empty()
    }

    pub fn legacy_api_key_configured(&self) -> bool {
        !self.legacy_api_key.is_empty()
    }

    pub fn machine_auth_configured(&self) -> bool {
        self.service_token_configured() || self.legacy_api_key_configured()
    }

    /// Whether the product accepts the token that HiveCore holds for it.
    pub fn accepted_by(&self, status: &ProductAuthStatusBody) -> bool {
        if self.in_process {
            return status.in_process_service_auth_enabled;
        }
        status.service_auth_enabled
            && !status.service_auth_expired
            && status.service_auth_scoped
            && !status.service_auth_legacy
    }

    pub fn auth_mode(&self) -> &'static str {
        if self.service_token_configured() {
            "service_token"
        } else if self.legacy_api_key_configured() {
            "legacy_api_key"
        } else {
            "none"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProductAuthStatusBody {
    #[serde(default)]
    pub auth_enabled: bool,
    #[serde(default)]
    pub service_auth_supported: bool,
    #[serde(default)]
    pub service_auth_configured: bool,
    #[serde(default)]
    pub service_auth_enabled: bool,
    #[serde(default)]
    pub service_auth_scoped: bool,
    #[serde(default)]
    pub service_auth_legacy: bool,
    #[serde(default)]
    pub service_auth_scopes: Vec<String>,
    #[serde(default)]
    pub service_auth_expired: bool,
    #[serde(default)]
    pub service_auth_expires_soon: bool,
    #[serde(default)]
    pub service_auth_known_scopes: Vec<String>,
    #[serde(default)]
    pub service_auth_token: Option<ProductAuthTokenStatus>,
    #[serde(default)]
    pub suite_bootstrap_enabled: bool,
    #[serde(default)]
    pub in_process_service_auth_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProductAuthTokenStatus {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub fingerprint: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub rotated_at: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
}

pub struct ProductProbeSnapshot {
    pub health: crate::models::ProductHealthSnapshot,
    pub hivecore: Option<patchhive_product_core::contract::HiveCoreLifecycleSupport>,
    pub actions: Vec<patchhive_product_core::contract::ProductAction>,
    pub links: Vec<patchhive_product_core::contract::ProductLink>,
    pub contract_checks: Vec<ProductContractCheck>,
    pub run_detail_template: String,
    pub recent_runs: Vec<patchhive_product_core::contract::ProductRunSummary>,
}

pub type DispatchActionInput = patchhive_product_core::contract::DispatchActionInput;

pub fn resolved_auth_mode(
    definition: &crate::state::ProductDefinition,
    auth: &ProductStoredAuth,
) -> String {
    if definition.slug == "hive-core" {
        "native".into()
    } else {
        auth.auth_mode().into()
    }
}

pub fn resolved_machine_auth_configured(
    definition: &crate::state::ProductDefinition,
    auth: &ProductStoredAuth,
) -> bool {
    definition.slug == "hive-core" || auth.machine_auth_configured()
}

pub fn resolved_service_token_configured(
    definition: &crate::state::ProductDefinition,
    auth: &ProductStoredAuth,
) -> bool {
    definition.slug != "hive-core" && auth.service_token_configured()
}

pub fn resolved_legacy_api_key_configured(
    definition: &crate::state::ProductDefinition,
    auth: &ProductStoredAuth,
) -> bool {
    definition.slug != "hive-core" && auth.legacy_api_key_configured()
}

/// Where HiveCore should reach a product's API.
///
/// An operator override always wins. Otherwise, when HiveCore is running inside
/// patchhive-backend, the product is mounted in the same process at
/// `<suite>/api/products/<slug>` — not on its standalone port. Defaulting to the
/// standalone port there would send every dispatch, health poll, and smoke check to
/// a port nothing is listening on.
///
/// The unified backend supplies its base URL explicitly at startup. An absent URL
/// means HiveCore is running standalone, so the per-product ports are correct.
pub fn resolve_api_url(
    override_url: Option<&str>,
    definition: &crate::state::ProductDefinition,
) -> String {
    let override_url = override_url.unwrap_or("").trim();
    if !override_url.is_empty() {
        return override_url.to_string();
    }

    match suite_base_url() {
        Some(base) => format!(
            "{}/api/products/{}",
            base.trim_end_matches('/'),
            definition.slug
        ),
        None => definition.default_api_url.to_string(),
    }
}

/// Base URL of the unified backend when HiveCore is mounted inside it.
pub fn suite_base_url() -> Option<String> {
    crate::suite_base_url()
        .map(str::to_string)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn pick_url(override_url: Option<&str>, default_url: &str) -> String {
    let override_url = override_url.unwrap_or("").trim();
    if override_url.is_empty() {
        default_url.to_string()
    } else {
        override_url.to_string()
    }
}

pub fn contract_check(
    id: impl Into<String>,
    label: impl Into<String>,
    path: impl Into<String>,
    ok: bool,
    status: impl Into<String>,
    error: impl Into<String>,
) -> ProductContractCheck {
    ProductContractCheck {
        id: id.into(),
        label: label.into(),
        path: path.into(),
        ok,
        status: status.into(),
        error: error.into(),
    }
}

pub fn contract_drift_count(checks: &[ProductContractCheck]) -> u32 {
    checks
        .iter()
        .filter(|check| {
            !check.ok
                && !matches!(
                    check.status.as_str(),
                    "locked" | "skipped" | "disabled" | "unconfigured"
                )
        })
        .count() as u32
}

pub fn contract_checks_for_unavailable_product(status: &str) -> Vec<ProductContractCheck> {
    let reason = if status == "disabled" {
        "Product is disabled in HiveCore settings."
    } else {
        "Product API URL is not configured."
    };
    [
        ("health", "Health", "/health"),
        ("startup_checks", "Startup checks", "/startup/checks"),
        ("capabilities", "Capabilities", "/capabilities"),
        ("runs", "Runs", "/runs"),
        ("run_detail", "Run detail", "/runs/{id}"),
    ]
    .into_iter()
    .map(|(id, label, path)| contract_check(id, label, path, false, status, reason))
    .collect()
}

pub fn contract_checks_for_failed_health() -> Vec<ProductContractCheck> {
    contract_checks_with_health_error("Could not reach /health.")
}

pub fn contract_checks_with_health_error(error: impl Into<String>) -> Vec<ProductContractCheck> {
    let error = error.into();
    vec![
        contract_check("health", "Health", "/health", false, "failed", error),
        contract_check(
            "startup_checks",
            "Startup checks",
            "/startup/checks",
            false,
            "skipped",
            "Health must pass before startup checks are meaningful.",
        ),
        contract_check(
            "capabilities",
            "Capabilities",
            "/capabilities",
            false,
            "skipped",
            "Health must pass before capabilities are meaningful.",
        ),
        contract_check(
            "runs",
            "Runs",
            "/runs",
            false,
            "skipped",
            "Health must pass before run history is meaningful.",
        ),
        contract_check(
            "run_detail",
            "Run detail",
            "/runs/{id}",
            false,
            "skipped",
            "Health must pass before run detail support is meaningful.",
        ),
    ]
}

pub fn authorized_request(
    request: reqwest::RequestBuilder,
    auth: &ProductStoredAuth,
) -> reqwest::RequestBuilder {
    if auth.service_token_configured() {
        request.header(SERVICE_TOKEN_HEADER, auth.service_token.trim())
    } else if auth.legacy_api_key_configured() {
        request.header("X-API-Key", auth.legacy_api_key.trim())
    } else {
        request
    }
}

pub fn authorized_get(
    client: &reqwest::Client,
    url: &str,
    auth: &ProductStoredAuth,
) -> reqwest::RequestBuilder {
    let request = client.get(url);
    authorized_request(request, auth)
}

pub fn build_target_url(
    api_url: &str,
    path: &str,
    query: &HashMap<String, String>,
) -> Result<Url, String> {
    let normalized = api_url.trim_end_matches('/');
    let path = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    let mut url = Url::parse(&format!("{normalized}{path}"))
        .map_err(|err| format!("Could not build product action URL: {err}"))?;
    if !query.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (key, value) in query {
            pairs.append_pair(key, value);
        }
    }
    Ok(url)
}

pub fn is_event_stream(response: &reqwest::Response) -> bool {
    let kind = response.headers().get(reqwest::header::CONTENT_TYPE);
    kind.and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| kind.starts_with("text/event-stream"))
}

pub fn parse_response_body(text: &str) -> Value {
    if text.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(text).unwrap_or_else(|_| json!({ "raw": text }))
    }
}

pub fn remote_error_message(value: &Value) -> Option<String> {
    value
        .get("error")
        .and_then(Value::as_str)
        .map(|message| message.to_string())
        .or_else(|| {
            value
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(Value::as_str)
                .map(|message| message.to_string())
        })
}

pub fn persist_product_override(product: ProductOverride) -> Result<(), String> {
    let mut overrides = crate::db::read_product_overrides().map_err(|err| err.to_string())?;
    overrides.insert(product.slug.clone(), product);
    let mut rows = overrides.into_values().collect::<Vec<_>>();
    rows.sort_by(|left, right| left.slug.cmp(&right.slug));
    crate::db::replace_product_overrides(&rows).map_err(|err| {
        tracing::warn!("failed to persist HiveCore product override: {err}");
        err.to_string()
    })
}

pub async fn fetch_product_auth_status(
    client: &reqwest::Client,
    api_url: &str,
) -> Result<ProductAuthStatusBody, String> {
    let normalized = api_url.trim_end_matches('/');
    let auth_status_url = format!("{normalized}/auth/status");
    let response = client
        .get(&auth_status_url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .map_err(|_| "Could not reach /auth/status.".to_string())?;

    if !response.status().is_success() {
        return Err(format!("/auth/status returned HTTP {}", response.status()));
    }

    response
        .json::<ProductAuthStatusBody>()
        .await
        .map_err(|err| format!("Could not parse /auth/status: {err}"))
}

pub async fn fetch_product_capabilities(
    client: &reqwest::Client,
    api_url: &str,
    auth: &ProductStoredAuth,
) -> Result<contract::ProductCapabilities, String> {
    let normalized = api_url.trim_end_matches('/');
    let capabilities_url = format!("{normalized}/capabilities");
    let response = authorized_get(client, &capabilities_url, auth)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .map_err(|_| "Could not reach /capabilities.".to_string())?;

    if !response.status().is_success() {
        return Err(format!("/capabilities returned HTTP {}", response.status()));
    }

    response
        .json::<contract::ProductCapabilities>()
        .await
        .map_err(|err| format!("Could not parse /capabilities: {err}"))
}

pub async fn fetch_product_runs(
    client: &reqwest::Client,
    api_url: &str,
    auth: &ProductStoredAuth,
) -> Result<contract::ProductRunsResponse, String> {
    if !auth.machine_auth_configured() {
        return Err("Product service token missing; recent runs unavailable.".into());
    }

    let normalized = api_url.trim_end_matches('/');
    let runs_url = format!("{normalized}/runs");
    let response = authorized_get(client, &runs_url, auth)
        .timeout(Duration::from_secs(3))
        .send()
        .await;

    let Ok(response) = response else {
        return Err("Could not reach /runs.".into());
    };

    if !response.status().is_success() {
        let status = response.status();
        let body: Value = response.json().await.unwrap_or_default();
        let reason = body["error"].as_str().unwrap_or("no reason given");
        let reason: String = reason.chars().take(300).collect();
        return Err(format!("/runs returned HTTP {status}: {reason}"));
    }

    response
        .json::<contract::ProductRunsResponse>()
        .await
        .map_err(|err| format!("Could not parse /runs: {err}"))
}
