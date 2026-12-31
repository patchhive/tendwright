//! The review that every patch needs before it is published.
//!
//! A configured TrustGate decides. If it fails, nothing is published. Without one, RepoReaper
//! runs TrustGate's engine itself, with the rules saved in its own database.

use anyhow::{Context, Result};
use patchhive_product_core::{
    repo_memory::{fetch_repo_memory_context, RepoMemoryContextRequest},
    scope_policy::normalize_repo_name,
    trust_gate::{self, trust_gate_url, TrustGateReview},
};
use patchhive_trust_gate_engine::{
    failguard::publish_failguard_candidate,
    models::{RepoRuleSet, ReviewResult},
    review::{review_diff, self_test, SAFE_SAMPLE},
    store,
};
use reqwest::Client;

use crate::db;

/// The review of exactly this diff. Anything but a verdict of `safe` is an error.
pub async fn require_safe_review(
    http: &Client,
    repo: &str,
    diff: &str,
    ai_source: &str,
) -> Result<TrustGateReview> {
    if trust_gate_url().is_some() {
        return trust_gate::require_safe_review(http, repo, diff, ai_source).await;
    }
    let review = built_in_review(http, repo, diff, ai_source).await?;
    let findings = review.findings.iter().map(serde_json::to_value);
    TrustGateReview {
        findings: findings.collect::<serde_json::Result<_>>()?,
        id: review.id,
        recommendation: review.recommendation,
        risk_score: review.risk_score,
        summary: review.summary,
    }
    .require_safe()
}

/// What TrustGate's `POST /review` does, without TrustGate.
pub async fn built_in_review(
    http: &Client,
    repo: &str,
    diff: &str,
    ai_source: &str,
) -> Result<ReviewResult> {
    let repo = normalize_repo_name(repo).context("a review needs an owner/repo name")?;
    anyhow::ensure!(!diff.trim().is_empty(), "there is no diff to review");
    let saved = store::get_rules(&*db::wait_for_conn().await?, &repo)?;
    let rules = RepoRuleSet {
        repo: repo.clone(),
        ..saved.unwrap_or_default()
    };
    let review = review_diff(http, &repo, diff, ai_source, rules, "manual", None).await;
    let keep = || store::save_review(&*db::get_conn()?, &review);
    db::save(&format!("the review of a patch for {repo}"), keep).await?;
    publish_failguard_candidate(http, &review).await;
    Ok(review)
}

/// Prove that a patch could be reviewed now. This says nothing about how a patch will do.
pub async fn prove_possible(http: &Client) -> Result<()> {
    if trust_gate_url().is_some() {
        return trust_gate::prove_review_is_possible(http, SAFE_SAMPLE).await;
    }
    self_test()?;
    store::list_rules(&*db::wait_for_conn().await?).context("could not read the saved rules")?;
    // A RepoMemory that does not answer turns every verdict into a warning.
    let sample = RepoMemoryContextRequest {
        repo: "patchhive/sample".into(),
        consumer: "trust-gate".into(),
        limit: 1,
        ..RepoMemoryContextRequest::default()
    };
    fetch_repo_memory_context(http, &sample).await?;
    Ok(())
}
