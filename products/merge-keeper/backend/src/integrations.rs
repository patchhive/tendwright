use anyhow::{anyhow, Context, Result};
use patchhive_product_core::peer_service::{peer_service, PeerProduct, PeerServiceAuth};
use patchhive_product_core::repo_memory::{repo_memory_url, RepoMemoryContextResponse};
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::models::{RepoMemoryContextPreview, ReviewBeeContext, TrustGateContext};

#[derive(Debug, Deserialize)]
struct ReviewBeeChecklistItem {
    #[serde(default)]
    title: String,
    #[serde(default)]
    status: String,
}

#[derive(Debug, Default, Deserialize)]
struct ReviewBeeMetrics {
    #[serde(default)]
    actionable_threads: u32,
    #[serde(default)]
    open_items: u32,
}

#[derive(Debug, Deserialize)]
struct ReviewBeeResult {
    #[serde(default)]
    status: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    metrics: ReviewBeeMetrics,
    #[serde(default)]
    checklist: Vec<ReviewBeeChecklistItem>,
}

#[derive(Debug, Default, Deserialize)]
struct TrustGateMetrics {
    #[serde(default)]
    blocked_findings: u32,
    #[serde(default)]
    warning_findings: u32,
}

#[derive(Debug, Deserialize)]
struct TrustGateFinding {
    #[serde(default)]
    label: String,
    #[serde(default)]
    severity: String,
    #[serde(default)]
    detail: String,
}

#[derive(Debug, Deserialize)]
struct TrustGateResult {
    #[serde(default)]
    recommendation: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    risk_score: u32,
    #[serde(default)]
    metrics: TrustGateMetrics,
    #[serde(default)]
    findings: Vec<TrustGateFinding>,
}

#[derive(Debug, Serialize)]
struct ReviewBeeRequest<'a> {
    repo: &'a str,
    pr_number: i64,
    publish_comment: bool,
}

#[derive(Debug, Serialize)]
struct TrustGateRequest<'a> {
    repo: &'a str,
    pr_number: i64,
    ai_source: &'a str,
    publish_status: bool,
}

fn trim_url(value: &str) -> String {
    value.trim().trim_end_matches('/').to_string()
}

fn env_value(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        std::env::var(name)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    })
}

pub fn review_bee_url() -> Option<String> {
    peer_service(PeerProduct::ReviewBee)
        .map(|configuration| configuration.base_url)
        .or_else(|| {
            env_value(&["PATCHHIVE_REVIEW_BEE_URL", "REVIEW_BEE_URL"]).map(|value| trim_url(&value))
        })
}

pub fn trust_gate_url() -> Option<String> {
    peer_service(PeerProduct::TrustGate)
        .map(|configuration| configuration.base_url)
        .or_else(|| {
            env_value(&[
                "PATCHHIVE_TRUST_GATE_URL",
                "PATCHHIVE_TRUSTGATE_URL",
                "TRUST_GATE_URL",
                "TRUSTGATE_URL",
            ])
            .map(|value| trim_url(&value))
        })
}

fn review_bee_auth() -> Option<PeerServiceAuth> {
    peer_service(PeerProduct::ReviewBee)
        .map(|configuration| configuration.auth)
        .or_else(|| {
            env_value(&[
                "PATCHHIVE_REVIEW_BEE_SERVICE_TOKEN",
                "REVIEW_BEE_SERVICE_TOKEN",
            ])
            .map(PeerServiceAuth::ServiceToken)
        })
        .or_else(|| {
            env_value(&["PATCHHIVE_REVIEW_BEE_API_KEY", "REVIEW_BEE_API_KEY"])
                .map(PeerServiceAuth::ApiKey)
        })
}

fn trust_gate_auth() -> Option<PeerServiceAuth> {
    peer_service(PeerProduct::TrustGate)
        .map(|configuration| configuration.auth)
        .or_else(|| {
            env_value(&[
                "PATCHHIVE_TRUST_GATE_SERVICE_TOKEN",
                "PATCHHIVE_TRUSTGATE_SERVICE_TOKEN",
                "TRUST_GATE_SERVICE_TOKEN",
                "TRUSTGATE_SERVICE_TOKEN",
            ])
            .map(PeerServiceAuth::ServiceToken)
        })
        .or_else(|| {
            env_value(&[
                "PATCHHIVE_TRUST_GATE_API_KEY",
                "PATCHHIVE_TRUSTGATE_API_KEY",
                "TRUST_GATE_API_KEY",
                "TRUSTGATE_API_KEY",
            ])
            .map(PeerServiceAuth::ApiKey)
        })
}

pub fn review_bee_configured() -> bool {
    review_bee_url().is_some()
}

pub fn trust_gate_configured() -> bool {
    trust_gate_url().is_some()
}

pub fn repo_memory_configured() -> bool {
    repo_memory_url().is_some()
}

/// A peer reads the pull request from GitHub itself, and each of its requests may take 30
/// seconds. HiveCore gives MergeKeeper ten minutes.
const PEER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

async fn post_json<TReq: Serialize, TRes: for<'de> Deserialize<'de>>(
    client: &Client,
    url: String,
    auth: Option<PeerServiceAuth>,
    body: &TReq,
) -> Result<TRes> {
    let mut request = client.post(url).timeout(PEER_TIMEOUT).json(body);
    if let Some(auth) = auth {
        request = auth.apply(request);
    }

    let response = request.send().await.context("Integration request failed")?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(anyhow!("Integration request failed: {status} {body}"));
    }

    response
        .json::<TRes>()
        .await
        .context("Could not decode integration response")
}

pub async fn fetch_review_bee_context(
    client: &Client,
    repo: &str,
    pr_number: i64,
) -> Result<Option<ReviewBeeContext>> {
    let Some(base_url) = review_bee_url() else {
        return Ok(None);
    };

    let response = post_json::<_, ReviewBeeResult>(
        client,
        format!("{base_url}/review/github/pr"),
        review_bee_auth(),
        &ReviewBeeRequest {
            repo,
            pr_number,
            publish_comment: false,
        },
    )
    .await?;

    Ok(Some(ReviewBeeContext {
        status: response.status,
        summary: response.summary,
        open_items: response.metrics.open_items,
        actionable_threads: response.metrics.actionable_threads,
        top_items: response
            .checklist
            .into_iter()
            .filter(|item| item.status == "open" || item.status == "mixed")
            .take(4)
            .map(|item| item.title)
            .collect(),
    }))
}

pub async fn fetch_trust_gate_context(
    client: &Client,
    repo: &str,
    pr_number: i64,
) -> Result<Option<TrustGateContext>> {
    let Some(base_url) = trust_gate_url() else {
        return Ok(None);
    };

    let response = post_json::<_, TrustGateResult>(
        client,
        format!("{base_url}/review/github/pr"),
        trust_gate_auth(),
        &TrustGateRequest {
            repo,
            pr_number,
            ai_source: "mergekeeper",
            publish_status: false,
        },
    )
    .await?;

    Ok(Some(TrustGateContext {
        recommendation: response.recommendation,
        summary: response.summary,
        risk_score: response.risk_score,
        blocked_findings: response.metrics.blocked_findings,
        warning_findings: response.metrics.warning_findings,
        top_findings: response
            .findings
            .into_iter()
            .take(4)
            .map(|finding| {
                format!(
                    "{} [{}]: {}",
                    finding.label,
                    if finding.severity.trim().is_empty() {
                        "signal"
                    } else {
                        finding.severity.as_str()
                    },
                    finding.detail
                )
            })
            .collect(),
    }))
}

/// `lesson_warnings` are the lessons that still hold the pull request.
pub fn repo_memory_preview(
    response: RepoMemoryContextResponse,
    lesson_warnings: Vec<String>,
) -> RepoMemoryContextPreview {
    // A lesson is also saved as a pinned policy. Its guardrail already speaks for it.
    let is_lesson = |memory_ref: &str| {
        let mut lessons = response.guardrails.iter();
        lessons.any(|lesson| lesson.memory_ref == memory_ref)
    };
    let own = || {
        let entries = response.entries.iter();
        entries.filter(|entry| !is_lesson(&entry.memory_ref))
    };
    let policy_entries = own().filter(|entry| entry.disposition == "policy").count() as u32;
    let pinned_entries = own().filter(|entry| entry.pinned).count() as u32;
    let top_entries = own()
        .take(4)
        .map(|entry| {
            if entry.title.trim().is_empty() {
                entry.detail.clone()
            } else {
                format!("{}: {}", entry.title, entry.detail)
            }
        })
        .collect();

    RepoMemoryContextPreview {
        policy_entries,
        pinned_entries,
        failguard_warnings: lesson_warnings.into_iter().take(4).collect(),
        top_entries,
        summary: response.summary,
        prompt_lines: response.prompt_lines.into_iter().take(4).collect(),
    }
}
