use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lesson_guard::{GuardState, LessonGuard};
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

/// One pull request or pasted diff, however many times TrustGate reviewed it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewedChange {
    /// The `incident_ref` that FailGuard candidates carry for this change.
    pub incident_ref: String,
    pub title: String,
    #[serde(default)]
    pub url: String,
    /// The latest review. The verdict and `paths` are from this one.
    pub review_id: String,
    pub reviewed_at: String,
    pub recommendation: String,
    pub paths: Vec<String>,
    /// Files that only earlier reviews of the same change contained.
    #[serde(default)]
    pub earlier_paths: Vec<String>,
    /// What the change did to the guard that was asked about, as far as its diff shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard_state: Option<GuardState>,
}

/// What TrustGate can say about the earlier changes of a repository, newest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewedChanges {
    pub changes: Vec<ReviewedChange>,
    /// Older reviews exist and were left out.
    pub older_left_out: bool,
    /// Saved reviews that could not be read.
    pub unreadable: u32,
}

/// TrustGate reviewed the diff and does not call it safe. Any other error means that there
/// was no review.
#[derive(Debug)]
pub struct PublicationBlocked(pub TrustGateReview);

impl std::fmt::Display for PublicationBlocked {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "TrustGate recommendation '{}' blocks publication: {}",
            self.0.recommendation, self.0.summary
        )
    }
}

impl std::error::Error for PublicationBlocked {}

impl TrustGateReview {
    pub fn permits_publication(&self) -> bool {
        self.recommendation.eq_ignore_ascii_case("safe")
    }

    /// What a history keeps about this review. `lessons` are the FailGuard lessons it matched.
    pub fn record(&self) -> Value {
        let lessons = self
            .findings
            .iter()
            .filter(|f| f["key"] == "failguard_policy");
        let lessons: Vec<&Value> = lessons
            .filter_map(|finding| finding["evidence"].as_array())
            .flatten()
            .collect();
        serde_json::json!({
            "review_id": self.id,
            "recommendation": self.recommendation,
            "risk_score": self.risk_score,
            "lessons": lessons,
        })
    }

    /// Anything but `safe` is an error.
    pub fn require_safe(self) -> Result<Self> {
        if self.permits_publication() {
            return Ok(self);
        }
        Err(anyhow!(PublicationBlocked(self)))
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

/// The changes TrustGate reviewed in a repository. `None` when TrustGate is not connected.
pub async fn fetch_reviewed_changes(
    client: &Client,
    repository: &str,
    guard: Option<&LessonGuard>,
) -> Result<Option<ReviewedChanges>> {
    let Some(base_url) = trust_gate_url() else {
        return Ok(None);
    };
    let response = apply_auth(client.post(format!("{base_url}/reviews/changes")))
        .json(&serde_json::json!({ "repo": repository, "guard": guard }))
        .send()
        .await
        .context("could not reach TrustGate")?;
    let status = response.status();
    if !status.is_success() {
        return Err(anyhow!("TrustGate answered HTTP {status}"));
    }
    let changes = response
        .json()
        .await
        .context("TrustGate returned malformed changes")?;
    Ok(Some(changes))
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
