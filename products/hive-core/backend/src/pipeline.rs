#[cfg(test)]
use std::collections::HashMap;

use patchhive_product_core::history::{HistoryResult, Rows};
use serde_json::{json, Value};

#[cfg(test)]
use crate::models::{ProductOverride, ProductOverrideInput};

mod ai;
mod approvals;
mod ask;
pub mod dispatch;
pub(crate) mod emergency_stop;
pub(crate) mod governance;
pub(crate) mod home;
mod mandates;
pub(crate) mod operations;
pub(crate) mod overview;
mod policy;
mod provision;
pub mod routes;
mod runbook;
mod search;
pub mod settings;
mod setup;
mod smoke;
mod suite_runs;
mod work_history;
mod work_ledger;

pub use ai::{explain_failure, summarize_incident};
pub use ask::ask;
pub mod types;

pub use types::{
    api_error, authorized_get, authorized_request, build_target_url, contract_check,
    contract_checks_for_failed_health, contract_checks_for_unavailable_product,
    contract_checks_with_health_error, contract_drift_count, fetch_product_auth_status,
    fetch_product_capabilities, fetch_product_runs, is_event_stream, parse_response_body,
    persist_product_override, pick_url, remote_error_message, resolve_api_url, resolved_auth_mode,
    resolved_legacy_api_key_configured, resolved_machine_auth_configured,
    resolved_service_token_configured, DispatchActionInput, ProductAuthStatusBody,
    ProductHealthBody, ProductProbeSnapshot, ProductStoredAuth, StartupChecksBody,
};

#[cfg(test)]
pub(crate) use patchhive_product_core::auth::SERVICE_TOKEN_HEADER;

pub use routes::{
    approvals, auth_status, begin_pr_budget_publication, capabilities,
    commit_pr_budget_reservation, deny_approval, dispatch_approved, dispatch_product_action,
    execute_toml_pipeline, first_stack_status, gen_key, gen_service_token, grant_approval, health,
    list_runbook_runs, list_suite_runs, login, overview, pair_first_stack, pr_budget_status,
    product_probes, product_run_detail, product_runs, products, provision_service_token,
    recent_actions, release_pr_budget_reservation, repository_policies, repository_policy_check,
    reserve_pr_budget, restart_setup_product, revoke_approval, rotate_service_token, run_detail,
    run_first_stack_smoke, run_product_runbook, run_setup_smoke_tier, runs, save_pr_budgets,
    save_repository_policies, save_settings, save_setup_product_env, settings, setup_product_logs,
    start_all_fleet, start_first_stack, start_ready_fleet, start_setup_product, start_suite_run,
    startup_checks_route, stop_first_stack, stop_setup_product, suite_run_detail,
    validate_github_token,
};

pub use emergency_stop::{emergency_stop_status, end_emergency_stop, engage_emergency_stop};
pub use governance::{governance_status, pause, resume, save_resource_policy};
pub use mandates::{
    activate_mandate, archive_mandate, create_mandate, list_conductor_ticks, list_mandates,
    mandate_detail, pause_mandate, run_conductor_tick, update_mandate,
};
pub use search::search;
pub use work_history::work_item_history;
pub use work_ledger::{
    ingest_findings, list_finding_receipts, list_suite_ledger, list_work_items, live_blast_radius,
    propose_work, work_item_detail,
};

/// How many of its own dispatch records HiveCore reads for its run history.
const LISTED_DISPATCHES: u32 = 100;

/// HiveCore's own history is what it asked the products to do. `made_run` names the run that
/// came of it, which the product lists and counts itself.
fn hive_core_action_run_values(limit: u32) -> HistoryResult<Rows<Value>> {
    let events = crate::db::recent_action_events(limit)?;
    let items = events.items.into_iter().map(dispatch_as_run).collect();
    Ok(Rows {
        items,
        unreadable: events.unreadable,
    })
}

fn dispatch_as_run(event: crate::models::ProductActionEvent) -> Value {
    let product = crate::state::product_catalog()
        .iter()
        .find(|product| product.slug == event.product_slug)
        .map_or(event.product_slug.as_str(), |product| &product.title);
    let status = crate::verdict::dispatch_status(&event);
    let summary = match (event.error.as_str(), event.remote_status) {
        ("", Some(code)) if status == "completed" => {
            format!("{product} finished it and answered with HTTP {code}.")
        }
        ("", Some(code)) => format!("{product} accepted the request with HTTP {code}."),
        ("", None) => format!("{product} has not answered yet."),
        (error, _) => error.to_string(),
    };
    json!({
        "id": event.id,
        "status": status,
        "title": format!("{}: {}", product, event.action_label),
        "summary": summary,
        "repository": dispatched_repository(&event),
        "created_at": event.created_at,
        "updated_at": event.created_at,
        "made_run": crate::verdict::run_made_by(&event),
        "product_slug": event.product_slug,
        "raw": event,
    })
}

fn dispatched_repository(event: &crate::models::ProductActionEvent) -> Option<&str> {
    let sent = &event.request_json;
    [sent, &sent["payload"], &sent["body"]]
        .iter()
        .find_map(|input| {
            ["repo", "repository", "target_repo"]
                .iter()
                .find_map(|key| input.get(key)?.as_str())
        })
}

#[cfg(test)]
fn sanitize_product_overrides(
    products: Vec<ProductOverrideInput>,
    existing: &HashMap<String, ProductOverride>,
) -> Vec<ProductOverride> {
    settings::sanitize_product_overrides(products, existing)
}

#[cfg(test)]
fn dispatch_service_token_issue(
    product_title: &str,
    action: &patchhive_product_core::contract::ProductAction,
    auth_status: &ProductAuthStatusBody,
) -> Option<(&'static str, String)> {
    dispatch::dispatch_service_token_issue(product_title, action, auth_status)
}

#[cfg(test)]
fn parse_dispatch_input(raw: Value) -> DispatchActionInput {
    dispatch::parse_dispatch_input(raw)
}

#[cfg(test)]
fn fill_path_template(path: &str, path_params: &HashMap<String, String>) -> Result<String, String> {
    dispatch::fill_path_template(path, path_params)
}

#[cfg(test)]
fn build_run_detail_path(template: &str, id: &str) -> Result<String, String> {
    overview::build_run_detail_path(template, id)
}

#[cfg(test)]
fn summarize_products(
    products: &[crate::models::ProductRuntimeItem],
) -> crate::models::OverviewSummary {
    overview::summarize_products(products)
}

#[cfg(test)]
mod tests {
    use super::{
        authorized_request, build_run_detail_path, contract_check, contract_drift_count,
        dispatch_service_token_issue, fill_path_template, parse_dispatch_input, pick_url,
        sanitize_product_overrides, summarize_products, ProductAuthStatusBody, ProductStoredAuth,
        SERVICE_TOKEN_HEADER,
    };
    use crate::models::{
        now_rfc3339, Observation, ProductHealthSnapshot, ProductHealthStatus, ProductOverride,
        ProductOverrideInput, ProductRuntimeItem,
    };
    use patchhive_product_core::contract;
    use reqwest::Client;
    use serde_json::json;
    use std::collections::HashMap;

    fn unobserved_health(status: ProductHealthStatus) -> ProductHealthSnapshot {
        ProductHealthSnapshot {
            runs_observed_at: None,
            status,
            health_endpoint: Observation::not_observed("test fixture"),
            version: Observation::not_observed("test fixture"),
            database_ok: Observation::not_observed("test fixture"),
            startup_checks: Observation::not_observed("test fixture"),
            capabilities: Observation::not_observed("test fixture"),
            runs: Observation::not_observed("test fixture"),
            checked_at: now_rfc3339(),
        }
    }

    #[test]
    fn summarize_products_counts_each_runtime_status() {
        let products = vec![
            ProductRuntimeItem {
                slug: "signal-hive".into(),
                title: "SignalHive".into(),
                icon: "\u{1F4E1}".into(),
                lane: "Visibility".into(),
                role: "role".into(),
                repo: "patchhive/signalhive".into(),
                enabled: true,
                frontend_url: String::new(),
                api_url: String::new(),
                auth_mode: "none".into(),
                machine_auth_configured: false,
                service_token_configured: false,
                legacy_api_key_configured: false,
                auth_status: Observation::not_observed("test fixture"),
                notes: String::new(),
                status: "online".into(),
                health: unobserved_health(ProductHealthStatus::Online),
                hivecore: None,
                actions: Vec::new(),
                links: Vec::new(),
                contract_checks: Vec::new(),
                contract_drift_count: 0,
                run_detail_template: String::new(),
                recent_runs: Vec::new(),
            },
            ProductRuntimeItem {
                slug: "repo-reaper".into(),
                title: "RepoReaper".into(),
                icon: "\u{2694}".into(),
                lane: "Action".into(),
                role: "role".into(),
                repo: "patchhive/reporeaper".into(),
                enabled: true,
                frontend_url: String::new(),
                api_url: String::new(),
                auth_mode: "none".into(),
                machine_auth_configured: false,
                service_token_configured: false,
                legacy_api_key_configured: false,
                auth_status: Observation::not_observed("test fixture"),
                notes: String::new(),
                status: "degraded".into(),
                health: unobserved_health(ProductHealthStatus::Degraded),
                hivecore: None,
                actions: Vec::new(),
                links: Vec::new(),
                contract_checks: Vec::new(),
                contract_drift_count: 0,
                run_detail_template: String::new(),
                recent_runs: Vec::new(),
            },
            ProductRuntimeItem {
                slug: "review-bee".into(),
                title: "ReviewBee".into(),
                icon: "\u{1F41D}".into(),
                lane: "Review".into(),
                role: "role".into(),
                repo: "patchhive/reviewbee".into(),
                enabled: true,
                frontend_url: String::new(),
                api_url: String::new(),
                auth_mode: "none".into(),
                machine_auth_configured: false,
                service_token_configured: false,
                legacy_api_key_configured: false,
                auth_status: Observation::not_observed("test fixture"),
                notes: String::new(),
                status: "unconfigured".into(),
                health: unobserved_health(ProductHealthStatus::Unconfigured),
                hivecore: None,
                actions: Vec::new(),
                links: Vec::new(),
                contract_checks: Vec::new(),
                contract_drift_count: 0,
                run_detail_template: String::new(),
                recent_runs: Vec::new(),
            },
            ProductRuntimeItem {
                slug: "merge-keeper".into(),
                title: "MergeKeeper".into(),
                icon: "\u{1F517}".into(),
                lane: "Merge".into(),
                role: "role".into(),
                repo: "patchhive/mergekeeper".into(),
                enabled: false,
                frontend_url: String::new(),
                api_url: String::new(),
                auth_mode: "none".into(),
                machine_auth_configured: false,
                service_token_configured: false,
                legacy_api_key_configured: false,
                auth_status: Observation::not_observed("test fixture"),
                notes: String::new(),
                status: "disabled".into(),
                health: unobserved_health(ProductHealthStatus::Disabled),
                hivecore: None,
                actions: Vec::new(),
                links: Vec::new(),
                contract_checks: Vec::new(),
                contract_drift_count: 0,
                run_detail_template: String::new(),
                recent_runs: Vec::new(),
            },
        ];

        let summary = summarize_products(&products);
        assert_eq!(summary.total_products, 4);
        assert_eq!(summary.enabled_products, 3);
        assert_eq!(summary.online_products, 1);
        assert_eq!(summary.degraded_products, 1);
        assert_eq!(summary.unconfigured_products, 1);
        assert_eq!(summary.disabled_products, 1);
    }

    #[test]
    fn pick_url_prefers_non_empty_override() {
        assert_eq!(
            pick_url(Some(" https://example.com "), "http://localhost:8010"),
            "https://example.com"
        );
        assert_eq!(
            pick_url(Some(""), "http://localhost:8010"),
            "http://localhost:8010"
        );
        assert_eq!(
            pick_url(None, "http://localhost:8010"),
            "http://localhost:8010"
        );
    }

    #[test]
    fn parse_dispatch_input_accepts_wrapped_payloads() {
        let input = parse_dispatch_input(json!({
            "path_params": { "name": "daily" },
            "query": { "dry": true },
            "payload": { "repo": "patchhive/example" }
        }));

        assert_eq!(input.path_params["name"], "daily");
        assert_eq!(input.query["dry"], "true");
        assert_eq!(input.payload["repo"], "patchhive/example");
    }

    #[test]
    fn parse_dispatch_input_treats_plain_object_as_payload() {
        let input = parse_dispatch_input(json!({ "repo": "patchhive/example" }));
        assert_eq!(input.payload["repo"], "patchhive/example");
        assert!(input.path_params.is_empty());
    }

    #[test]
    fn fill_path_template_requires_all_path_params() {
        let mut params = HashMap::new();
        params.insert("name".into(), "daily".into());
        assert_eq!(
            fill_path_template("/schedules/{name}/run", &params).unwrap(),
            "/schedules/daily/run"
        );
        assert!(fill_path_template("/schedules/{missing}/run", &params).is_err());
    }

    #[test]
    fn build_run_detail_path_rejects_unsafe_ids() {
        assert_eq!(
            build_run_detail_path("/runs/{id}", "run_123").unwrap(),
            "/runs/run_123"
        );
        assert!(build_run_detail_path("/runs/{id}", "../secret").is_err());
        assert!(build_run_detail_path("/runs/{id}", "run?x=1").is_err());
    }

    #[test]
    fn contract_drift_ignores_operator_locked_states() {
        let checks = vec![
            contract_check("health", "Health", "/health", true, "ok", ""),
            contract_check("runs", "Runs", "/runs", false, "locked", "API key missing"),
            contract_check("detail", "Run detail", "/runs/{id}", false, "missing", ""),
        ];
        assert_eq!(contract_drift_count(&checks), 1);
    }

    #[test]
    fn sanitize_product_overrides_replaces_legacy_key_when_service_token_is_supplied() {
        let existing = HashMap::from([(
            "signal-hive".to_string(),
            ProductOverride {
                slug: "signal-hive".into(),
                frontend_url: String::new(),
                api_url: "http://localhost:8010".into(),
                service_token: String::new(),
                legacy_api_key: "signal-operator".into(),
                enabled: true,
                notes: String::new(),
                updated_at: now_rfc3339(),
            },
        )]);

        let sanitized = sanitize_product_overrides(
            vec![ProductOverrideInput {
                slug: "signal-hive".into(),
                frontend_url: String::new(),
                api_url: "http://localhost:8010".into(),
                service_token: Some("svc_signal".into()),
                legacy_api_key: None,
                enabled: true,
                notes: String::new(),
            }],
            &existing,
        );

        assert_eq!(sanitized.len(), 1);
        assert_eq!(sanitized[0].service_token, "svc_signal");
        assert!(sanitized[0].legacy_api_key.is_empty());
    }

    #[test]
    fn a_product_in_this_process_needs_no_token_of_its_own() {
        let status = super::ProductAuthStatusBody {
            in_process_service_auth_enabled: true,
            ..Default::default()
        };
        let here = ProductStoredAuth {
            in_process: true,
            ..Default::default()
        };
        assert!(here.accepted_by(&status));
        assert!(!here.accepted_by(&Default::default()));
        assert!(!ProductStoredAuth::default().accepted_by(&status));
    }

    #[test]
    fn authorized_request_prefers_service_token_header() {
        let request = authorized_request(
            Client::new().get("http://example.com"),
            &ProductStoredAuth {
                service_token: "svc_signal".into(),
                legacy_api_key: "signal-operator".into(),
                in_process: false,
            },
        )
        .build()
        .expect("request should build");

        assert_eq!(
            request
                .headers()
                .get(SERVICE_TOKEN_HEADER)
                .and_then(|value| value.to_str().ok()),
            Some("svc_signal")
        );
        assert!(request.headers().get("X-API-Key").is_none());
    }

    #[test]
    fn dispatch_service_token_issue_blocks_legacy_machine_tokens() {
        let action = contract::action(
            "scan",
            "Run signal scan",
            "POST",
            "/scan",
            "",
            true,
            contract::ActionSafety::automatic(contract::ActionEffect::WritesLocalState),
        );
        let auth_status = ProductAuthStatusBody {
            service_auth_enabled: true,
            service_auth_scoped: false,
            service_auth_legacy: true,
            service_auth_scopes: vec!["runs:read".into()],
            ..ProductAuthStatusBody::default()
        };

        let issue = dispatch_service_token_issue("SignalHive", &action, &auth_status)
            .expect("legacy token should be rejected");
        assert_eq!(issue.0, "service_token_rotation_required");
    }

    #[test]
    fn a_saved_token_sends_a_persons_decision_to_the_products_own_page() {
        let action = contract::action(
            "promote",
            "Promote a lesson",
            "POST",
            "/lessons/{id}/promote",
            "",
            true,
            contract::ActionSafety::operator_required(contract::ActionEffect::WritesLocalState),
        )
        .decision();
        let auth_status = ProductAuthStatusBody {
            service_auth_enabled: true,
            service_auth_scoped: true,
            service_auth_scopes: vec!["runs:read".into(), "actions:dispatch".into()],
            ..ProductAuthStatusBody::default()
        };

        let (code, message) =
            dispatch_service_token_issue("RepoMemory", &action, &auth_status).unwrap();
        assert_eq!(code, "operator_decision_required");
        assert!(message.contains("Open RepoMemory"), "{message}");
    }

    #[test]
    fn dispatch_service_token_issue_blocks_expired_machine_tokens() {
        let action = contract::action(
            "scan",
            "Run signal scan",
            "POST",
            "/scan",
            "",
            true,
            contract::ActionSafety::automatic(contract::ActionEffect::WritesLocalState),
        );
        let auth_status = ProductAuthStatusBody {
            service_auth_enabled: true,
            service_auth_scoped: true,
            service_auth_expired: true,
            service_auth_scopes: vec!["actions:dispatch".into()],
            ..ProductAuthStatusBody::default()
        };

        let issue = dispatch_service_token_issue("SignalHive", &action, &auth_status)
            .expect("expired token should be rejected");
        assert_eq!(issue.0, "service_token_expired");
    }
}
