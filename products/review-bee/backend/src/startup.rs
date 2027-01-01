use patchhive_product_core::{
    github_auth::verify_github_token,
    github_permissions::GitHubPermissionProfile,
    sqlite::db_path_message,
    startup::{StartupCheck, StartupCheckLevel},
};
use reqwest::Client;

pub async fn validate_config(client: &Client) -> Vec<StartupCheck> {
    let mut checks = Vec::new();

    checks.push(StartupCheck::info(db_path_message(
        "ReviewBee",
        crate::db::db_path(),
    )));

    if crate::auth::auth_enabled() {
        checks.push(StartupCheck::info("API-key auth is enabled for ReviewBee."));
    } else {
        checks.push(StartupCheck::warn(
            "API-key auth is not enabled yet. Generate a key before exposing ReviewBee beyond local development.",
        ).with_identity("api_key_auth", "missing"));
    }

    let github_profile = GitHubPermissionProfile::PrReview;
    match verify_github_token(client).await {
        Ok(_) => checks.push(github_profile.ready_check()),
        Err(err) => checks.push(
            github_profile.validation_failed_check(err.to_string(), StartupCheckLevel::Error),
        ),
    }

    if crate::github::comment_publish_configured() {
        checks.push(StartupCheck::info(
            "REVIEW_BEE_GITHUB_TOKEN_RW is configured, so webhook runs and runs that ask for it are published. Target write access is verified only after a successful comment write.",
        ));
    } else {
        checks.push(StartupCheck::info(
            "REVIEW_BEE_GITHUB_TOKEN_RW is not configured. ReviewBee remains read-only and will not fall back to the shared read credential for publishing.",
        ));
    }

    if crate::github::webhook_secret_configured() {
        checks.push(StartupCheck::info(
            "GitHub webhook secret is configured. ReviewBee can auto-refresh on supported PR review events.",
        ));
    } else {
        checks.push(StartupCheck::warn(
            "REVIEW_BEE_GITHUB_WEBHOOK_SECRET is not configured. The /webhooks/github endpoint will reject webhook delivery until it is set.",
        ).with_identity("github_webhook_secret", "missing"));
    }

    if crate::github::public_url_configured() {
        checks.push(StartupCheck::info(
            "REVIEW_BEE_PUBLIC_URL is configured. Maintained PR comments can deep-link back to ReviewBee history pages.",
        ));
    } else {
        checks.push(StartupCheck::warn(
            "REVIEW_BEE_PUBLIC_URL is not configured. ReviewBee can still post PR comments, but they will not include a public details link.",
        ).with_identity("public_url", "missing"));
    }

    checks.push(StartupCheck::info(
        "ReviewBee clusters actionable PR review feedback into a merge checklist, keeps a local history of prior runs, and can maintain a single PR comment artifact when GitHub publishing is enabled.",
    ));

    checks
}
