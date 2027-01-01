use patchhive_product_core::{
    github_auth::verify_github_token,
    github_permissions::GitHubPermissionProfile,
    sqlite::db_path_message,
    startup::{StartupCheck, StartupCheckLevel},
};
use reqwest::Client;

/// MergeKeeper works without this product. A page for MergeKeeper alone sets these apart.
fn not_connected(message: &str) -> StartupCheck {
    StartupCheck::info(message).with_identity("optional_connection", "not_connected")
}

pub async fn validate_config(client: &Client) -> Vec<StartupCheck> {
    let mut checks = Vec::new();

    checks.push(StartupCheck::info(db_path_message(
        "MergeKeeper",
        crate::db::db_path(),
    )));

    if crate::auth::auth_enabled() {
        checks.push(StartupCheck::info(
            "API-key auth is enabled for MergeKeeper.",
        ));
    } else {
        checks.push(StartupCheck::warn(
            "API-key auth is not enabled yet. Generate a key before exposing MergeKeeper beyond local development.",
        ).with_identity("api_key_auth", "missing"));
    }

    let github_profile = GitHubPermissionProfile::MergeReadiness;
    match verify_github_token(client).await {
        Ok(_) => checks.push(github_profile.ready_check()),
        Err(err) => checks.push(
            github_profile.validation_failed_check(err.to_string(), StartupCheckLevel::Error),
        ),
    }

    if crate::github::report_publish_configured() {
        checks.push(StartupCheck::info(
            "MERGE_KEEPER_GITHUB_TOKEN_RW is configured, so webhook runs and runs that ask for it are published. Target write access is verified only after a successful publish.",
        ));
    } else {
        checks.push(StartupCheck::info(
            "MERGE_KEEPER_GITHUB_TOKEN_RW is not configured. MergeKeeper remains read-only and will not fall back to the shared read credential for publishing.",
        ));
    }

    checks.push(StartupCheck::info(
        "MergeKeeper reads pull request merge pressure and returns a simple readiness state: ready, hold, or blocked.",
    ));
    if crate::pipeline::assessment::approval_required_default() {
        checks.push(StartupCheck::info(
            "Approval policy defaults to required. Manual runs can disable it for repos that do not require review approval.",
        ));
    } else {
        checks.push(StartupCheck::info(
            "Approval policy defaults to optional. Manual runs can still require approval per assessment.",
        ));
    }

    if !crate::pipeline::assessment::checks_required() {
        checks.push(StartupCheck::info(
            "MERGE_KEEPER_REQUIRE_CHECKS is off. A pull request can be ready without a single check.",
        ));
    }

    if let Some(url) = crate::integrations::review_bee_url() {
        checks.push(StartupCheck::info(format!(
            "ReviewBee integration is configured at {url}. MergeKeeper can layer active review churn into readiness."
        )));
    } else {
        checks.push(not_connected(
            "ReviewBee integration is not configured. MergeKeeper will rely on GitHub review state alone.",
        ));
    }

    if let Some(url) = crate::integrations::trust_gate_url() {
        checks.push(StartupCheck::info(format!(
            "TrustGate integration is configured at {url}. MergeKeeper can keep risky PRs on hold even when checks are green."
        )));
    } else {
        checks.push(not_connected(
            "TrustGate integration is not configured. MergeKeeper will not layer diff-risk policy into readiness yet.",
        ));
    }

    if patchhive_product_core::repo_memory::repo_memory_url().is_some() {
        checks.push(StartupCheck::info(
            "RepoMemory integration is configured. MergeKeeper can pull repo-specific expectations into its merge call.",
        ));
    } else {
        checks.push(not_connected(
            "RepoMemory integration is not configured. MergeKeeper will skip repo-specific memory hints for now.",
        ));
    }

    if crate::github::webhook_secret_configured() {
        checks.push(StartupCheck::info(
            "GitHub webhook secret is configured. MergeKeeper can refresh itself from supported PR events.",
        ));
    } else {
        checks.push(StartupCheck::info(
            "GitHub webhook secret is not configured. MergeKeeper will stay manual until MERGE_KEEPER_GITHUB_WEBHOOK_SECRET is set.",
        ));
    }

    if crate::github::public_url_configured() {
        checks.push(StartupCheck::info(
            "Public URL is configured. MergeKeeper can link PR comments back to a shareable run view.",
        ));
    } else {
        checks.push(StartupCheck::info(
            "Public URL is not configured. GitHub artifacts can still be published when the token has write access, but deep links back to the app stay local-only.",
        ));
    }

    checks
}
