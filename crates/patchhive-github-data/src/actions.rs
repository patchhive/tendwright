//! Reads that tie GitHub Actions runs to one commit or one workflow.

use anyhow::{Context, Result};
use reqwest::Client;

use crate::client::{
    ensure_valid_repo, get_paginated_field_json, get_public_json, github_token,
    GITHUB_DATA_USER_AGENT,
};
use crate::models::{GitHubActionsWorkflow, GitHubActionsWorkflowRun, GitHubCommit};

/// GitHub lists no more than this many runs for a filtered request.
const MAX_ITEMS: usize = 1000;

/// The newest commit of a branch or tag.
pub async fn fetch_newest_commit(client: &Client, repo: &str, git_ref: &str) -> Result<String> {
    ensure_valid_repo(repo)?;
    let query = [
        ("sha", git_ref.trim().to_string()),
        ("per_page", "1".into()),
    ];
    let commits: Vec<GitHubCommit> =
        get_public_json(client, &format!("/repos/{repo}/commits"), &query).await?;
    let newest = commits.into_iter().next();
    Ok(newest
        .with_context(|| format!("`{git_ref}` has no commits"))?
        .sha)
}

/// Every run for one commit, newest first.
pub async fn fetch_commit_runs(
    client: &Client,
    repo: &str,
    sha: &str,
) -> Result<Vec<GitHubActionsWorkflowRun>> {
    let query = [("head_sha", sha.to_string())];
    list(client, repo, "runs", &query, "workflow_runs", MAX_ITEMS).await
}

/// The newest runs of one workflow on a branch, newest first.
pub async fn fetch_runs_of_workflow(
    client: &Client,
    repo: &str,
    workflow_id: i64,
    branch: &str,
    limit: usize,
) -> Result<Vec<GitHubActionsWorkflowRun>> {
    let query = [("branch", branch.to_string())];
    let path = format!("workflows/{workflow_id}/runs");
    list(client, repo, &path, &query, "workflow_runs", limit).await
}

/// Every workflow GitHub knows in a repository, switched off ones included.
pub async fn fetch_workflows(client: &Client, repo: &str) -> Result<Vec<GitHubActionsWorkflow>> {
    list(client, repo, "workflows", &[], "workflows", MAX_ITEMS).await
}

async fn list<T: serde::de::DeserializeOwned>(
    client: &Client,
    repo: &str,
    path: &str,
    query: &[(&str, String)],
    key: &str,
    limit: usize,
) -> Result<Vec<T>> {
    ensure_valid_repo(repo)?;
    get_paginated_field_json(
        client,
        GITHUB_DATA_USER_AGENT,
        &format!("/repos/{repo}/actions/{path}"),
        query,
        github_token().as_deref(),
        key,
        limit,
    )
    .await
}
