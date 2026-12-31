use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::lesson_guard::{GuardResult, GuardState, LessonGuard};
use crate::peer_service::{peer_service, PeerProduct, PeerServiceAuth};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepoMemoryContextRequest {
    pub repo: String,
    #[serde(default)]
    pub consumer: String,
    #[serde(default)]
    pub changed_paths: Vec<String>,
    #[serde(default)]
    pub task_summary: String,
    #[serde(default)]
    pub diff_summary: String,
    #[serde(default = "default_context_limit")]
    pub limit: u32,
    /// The change this is about. FailGuard keeps one outcome record for each. Leave it out
    /// when there is no change yet, or when the request is only a trial.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<ChangeIdentity>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ChangeIdentity {
    /// The same value as `incident_ref` in a [`FailGuardCandidateRequest`].
    pub change_ref: String,
    /// The commit that was checked. Leave it empty unless `changed_paths` is complete,
    /// deleted and renamed files included.
    #[serde(default)]
    pub revision: String,
    #[serde(default)]
    pub title: String,
}

/// What became of a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeResult {
    Merged,
    ClosedUnmerged,
    Reopened,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeResultRequest {
    pub repo: String,
    pub change_ref: String,
    pub result: ChangeResult,
}

/// Facts about one commit of a change. RepoMemory decides what they mean.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuardResultsRequest {
    pub repo: String,
    pub change: ChangeIdentity,
    pub results: Vec<GuardResult>,
}

fn default_context_limit() -> u32 {
    6
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepoMemoryContextEvidence {
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub excerpt: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepoMemoryContextEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub memory_ref: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub prompt_line: String,
    #[serde(default)]
    pub confidence: f64,
    #[serde(default)]
    pub frequency: u32,
    #[serde(default)]
    pub retrieval_score: f64,
    #[serde(default)]
    pub disposition: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub matched_paths: Vec<String>,
    #[serde(default)]
    pub matched_terms: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub evidence: Vec<RepoMemoryContextEvidence>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepoMemoryContextResponse {
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub consumer: String,
    #[serde(default)]
    pub run_id: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub prompt_lines: Vec<String>,
    #[serde(default)]
    pub entries: Vec<RepoMemoryContextEntry>,
    #[serde(default)]
    pub guardrails: Vec<FailGuardGuardrailMatch>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FailGuardGuardrailMatch {
    #[serde(default)]
    pub guardrail_id: String,
    #[serde(default)]
    pub memory_ref: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub prevention: String,
    #[serde(default)]
    pub consumer: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub instruction: String,
    #[serde(default)]
    pub matched_paths: Vec<String>,
    #[serde(default)]
    pub matched_terms: Vec<String>,
    #[serde(default)]
    pub match_id: String,
    #[serde(default)]
    pub matched_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard: Option<LessonGuard>,
    /// Filled in by the product that reads the change. RepoMemory does not see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard_state: Option<GuardState>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FailGuardCandidateRequest {
    pub repo: String,
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub source_ref: String,
    /// What counts as one failure. Reports that share it are counted once. Defaults to
    /// `source_ref`.
    #[serde(default)]
    pub incident_ref: String,
    pub title: String,
    pub outcome: String,
    #[serde(default)]
    pub lesson: String,
    #[serde(default)]
    pub prevention: String,
    #[serde(default)]
    pub affected_paths: Vec<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub confidence: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FailGuardCandidateResponse {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub candidate: serde_json::Value,
}

pub fn repo_memory_url() -> Option<String> {
    peer_service(PeerProduct::RepoMemory)
        .map(|configuration| configuration.base_url)
        .or_else(|| {
            std::env::var("PATCHHIVE_REPO_MEMORY_URL")
                .ok()
                .or_else(|| std::env::var("REPO_MEMORY_URL").ok())
                .map(|value| value.trim().trim_end_matches('/').to_string())
                .filter(|value| !value.is_empty())
        })
}

fn repo_memory_auth() -> Option<PeerServiceAuth> {
    peer_service(PeerProduct::RepoMemory)
        .map(|configuration| configuration.auth)
        .or_else(|| {
            std::env::var("PATCHHIVE_REPO_MEMORY_SERVICE_TOKEN")
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .map(PeerServiceAuth::ServiceToken)
        })
        .or_else(|| {
            std::env::var("PATCHHIVE_REPO_MEMORY_API_KEY")
                .ok()
                .or_else(|| std::env::var("REPO_MEMORY_API_KEY").ok())
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .map(PeerServiceAuth::ApiKey)
        })
}

pub async fn fetch_repo_memory_context(
    client: &Client,
    request: &RepoMemoryContextRequest,
) -> Result<Option<RepoMemoryContextResponse>> {
    let Some(base_url) = repo_memory_url() else {
        return Ok(None);
    };

    let url = format!("{base_url}/context");
    let mut http = client.post(url).json(request);
    if let Some(auth) = repo_memory_auth() {
        http = auth.apply(http);
    }

    let response = http
        .send()
        .await
        .context("RepoMemory context request failed")?;

    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        // RepoMemory has not read this repository yet.
        return Ok(None);
    }
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(anyhow!(
            "RepoMemory context request failed: {status} {body}"
        ));
    }

    let parsed = response
        .json::<RepoMemoryContextResponse>()
        .await
        .context("Could not decode RepoMemory context response")?;

    Ok(Some(parsed))
}

pub async fn submit_failguard_candidate(
    client: &Client,
    request: &FailGuardCandidateRequest,
) -> Result<Option<FailGuardCandidateResponse>> {
    let Some(base_url) = repo_memory_url() else {
        return Ok(None);
    };

    let url = format!("{base_url}/failguard/candidates");
    let mut http = client.post(url).json(request);
    if let Some(auth) = repo_memory_auth() {
        http = auth.apply(http);
    }

    let response = http
        .send()
        .await
        .context("RepoMemory FailGuard candidate request failed")?;

    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(anyhow!(
            "RepoMemory FailGuard candidate request failed: {status} {body}"
        ));
    }

    let parsed = response
        .json::<FailGuardCandidateResponse>()
        .await
        .context("Could not decode RepoMemory FailGuard candidate response")?;

    Ok(Some(parsed))
}

/// Tells FailGuard what became of a pull request. `None` when RepoMemory is not connected,
/// otherwise how many outcome records there are for it.
pub async fn report_change_result(
    client: &Client,
    request: &ChangeResultRequest,
) -> Result<Option<u64>> {
    report(client, "failguard/changes/result", request).await
}

/// Tells FailGuard what became of the tests that guard its lessons. Answers like
/// `report_change_result`.
pub async fn report_guard_results(
    client: &Client,
    request: &GuardResultsRequest,
) -> Result<Option<u64>> {
    report(client, "failguard/changes/checks", request).await
}

async fn report(client: &Client, path: &str, request: &impl Serialize) -> Result<Option<u64>> {
    let Some(base_url) = repo_memory_url() else {
        return Ok(None);
    };
    let mut http = client.post(format!("{base_url}/{path}")).json(request);
    if let Some(auth) = repo_memory_auth() {
        http = auth.apply(http);
    }
    let response = http.send().await.context("could not reach RepoMemory")?;
    let status = response.status();
    if !status.is_success() {
        return Err(anyhow!("RepoMemory answered HTTP {status}"));
    }
    let answer: serde_json::Value = response
        .json()
        .await
        .context("RepoMemory returned a malformed answer")?;
    Ok(Some(answer["records"].as_u64().unwrap_or(0)))
}
