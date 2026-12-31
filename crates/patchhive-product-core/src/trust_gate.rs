use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::peer_service::{peer_service, PeerProduct, PeerServiceAuth};

#[derive(Debug, Clone, Serialize)]
struct ReviewRequest<'a> {
    repo: &'a str,
    diff: &'a str,
    ai_source: &'a str,
    dry_run: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TrustGateReview {
    pub id: String,
    pub recommendation: String,
    pub risk_score: u32,
    pub summary: String,
    #[serde(default)]
    pub findings: Vec<Value>,
}

/// TrustGate reviewed the diff and does not call it safe. Any other error means that there
/// was no review.
#[derive(Debug)]
pub struct PublicationBlocked(String);

impl std::fmt::Display for PublicationBlocked {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for PublicationBlocked {}

impl TrustGateReview {
    pub fn permits_publication(&self) -> bool {
        self.recommendation.eq_ignore_ascii_case("safe")
    }

    /// Anything but `safe` is an error.
    pub fn require_safe(self) -> Result<Self> {
        if self.permits_publication() {
            return Ok(self);
        }
        Err(anyhow!(PublicationBlocked(format!(
            "TrustGate recommendation '{}' blocks publication: {}",
            self.recommendation, self.summary
        ))))
    }
}

pub fn trust_gate_url() -> Option<String> {
    peer_service(PeerProduct::TrustGate)
        .map(|configuration| configuration.base_url)
        .or_else(|| {
            std::env::var("PATCHHIVE_TRUST_GATE_URL")
                .ok()
                .or_else(|| std::env::var("TRUST_GATE_URL").ok())
                .map(|value| value.trim().trim_end_matches('/').to_owned())
                .filter(|value| !value.is_empty())
        })
}

fn apply_auth(request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    if let Some(configuration) = peer_service(PeerProduct::TrustGate) {
        return configuration.auth.apply(request);
    }
    if let Some(token) = std::env::var("PATCHHIVE_TRUST_GATE_SERVICE_TOKEN")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
    {
        return PeerServiceAuth::ServiceToken(token).apply(request);
    }
    if let Some(key) = std::env::var("PATCHHIVE_TRUST_GATE_API_KEY")
        .ok()
        .or_else(|| std::env::var("TRUST_GATE_API_KEY").ok())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
    {
        return PeerServiceAuth::ApiKey(key).apply(request);
    }
    request
}

/// Review a generated diff through TrustGate and fail closed on absence,
/// transport failure, malformed evidence, or any recommendation other than safe.
pub async fn require_safe_review(
    client: &Client,
    repository: &str,
    diff: &str,
    ai_source: &str,
) -> Result<TrustGateReview> {
    let request = ReviewRequest {
        repo: repository,
        diff,
        ai_source,
        dry_run: false,
    };
    ask(client, &request).await?.require_safe()
}

/// Prove that TrustGate would review a change now: it is reachable, it accepts our key, and it
/// calls a harmless change safe. TrustGate keeps no record of it.
pub async fn prove_review_is_possible(client: &Client, safe_sample: &str) -> Result<()> {
    let request = ReviewRequest {
        repo: "patchhive/sample",
        diff: safe_sample,
        ai_source: "readiness-check",
        dry_run: true,
    };
    let review = ask(client, &request).await?;
    if review.permits_publication() {
        return Ok(());
    }
    let findings: Vec<_> = review
        .findings
        .iter()
        .filter_map(|finding| finding["detail"].as_str())
        .collect();
    Err(anyhow!(
        "TrustGate answers `{}` to a harmless change. {}",
        review.recommendation,
        findings.join(" ")
    ))
}

async fn ask(client: &Client, request: &ReviewRequest<'_>) -> Result<TrustGateReview> {
    let base_url =
        trust_gate_url().ok_or_else(|| anyhow!("PATCHHIVE_TRUST_GATE_URL is not set"))?;
    let response = apply_auth(client.post(format!("{base_url}/review")))
        .json(request)
        .send()
        .await
        .context("TrustGate review request failed")?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(anyhow!("TrustGate review returned HTTP {status}: {body}"));
    }
    serde_json::from_str(&body).context("TrustGate returned malformed review evidence")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_is_publication_authority() {
        let review = TrustGateReview {
            id: "review-1".into(),
            recommendation: "warn".into(),
            risk_score: 50,
            summary: "review required".into(),
            findings: Vec::new(),
        };
        assert!(!review.permits_publication());
    }
}
