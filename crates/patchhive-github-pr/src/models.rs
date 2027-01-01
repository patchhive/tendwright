use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubPullRequestDetail {
    #[serde(default)]
    pub repo: String,
    pub number: i64,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub merged: bool,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub mergeable: Option<bool>,
    #[serde(default)]
    pub mergeable_state: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub head_repo: String,
    #[serde(default)]
    pub head_sha: String,
    #[serde(default)]
    pub head_ref: String,
    #[serde(default)]
    pub base_ref: String,
    /// None when GitHub did not say, which is not the same as an empty change.
    #[serde(default)]
    pub additions: Option<u32>,
    #[serde(default)]
    pub deletions: Option<u32>,
    #[serde(default)]
    pub changed_files: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubPullReview {
    pub id: i64,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub submitted_at: String,
    #[serde(default)]
    pub author_login: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubPullReviewThreadComment {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub author_login: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubPullReviewThread {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub is_resolved: bool,
    #[serde(default)]
    pub is_outdated: bool,
    #[serde(default)]
    pub comments: Vec<GitHubPullReviewThreadComment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubCheckRunRequest {
    pub name: String,
    pub head_sha: String,
    pub conclusion: String,
    #[serde(default)]
    pub external_id: String,
    #[serde(default)]
    pub details_url: Option<String>,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubCheckRunResult {
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub api_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubCommitStatusRequest {
    pub sha: String,
    pub state: String,
    pub context: String,
    pub description: String,
    #[serde(default)]
    pub target_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubCommitStatusResult {
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubManagedCommentResult {
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub html_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubStatusContext {
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub target_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubCheckRunSummary {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub conclusion: String,
    #[serde(default)]
    pub html_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitHubCommitHealth {
    #[serde(default)]
    pub combined_state: String,
    #[serde(default)]
    pub successful_contexts: u32,
    #[serde(default)]
    pub pending_contexts: u32,
    #[serde(default)]
    pub failing_contexts: u32,
    #[serde(default)]
    pub neutral_contexts: u32,
    #[serde(default)]
    pub successful_checks: u32,
    #[serde(default)]
    pub pending_checks: u32,
    #[serde(default)]
    pub failing_checks: u32,
    #[serde(default)]
    pub neutral_checks: u32,
    #[serde(default)]
    pub statuses: Vec<GitHubStatusContext>,
    #[serde(default)]
    pub check_runs: Vec<GitHubCheckRunSummary>,
}

/// What a branch requires before it takes a pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitHubMergeRequirements {
    /// Names of statuses and check runs.
    pub checks: BTreeSet<String>,
    /// Approvals that a ruleset asks for.
    pub approvals: u32,
    /// A ruleset asks for a code owner's review, and one is still awaited.
    pub code_owner_review: bool,
    /// GitHub's own summary: `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED` or nothing.
    pub review_decision: String,
}

impl GitHubMergeRequirements {
    /// What is still missing, apart from the checks named in `own`.
    pub fn missing(
        &self,
        health: &GitHubCommitHealth,
        approvals: u32,
        own: &[&str],
    ) -> Vec<String> {
        let mut missing = Vec::new();
        let decision = self.review_decision.as_str();
        if self.code_owner_review
            || matches!(decision, "REVIEW_REQUIRED" | "CHANGES_REQUESTED")
            || (decision != "APPROVED" && approvals < self.approvals)
        {
            missing.push("a required review".into());
        }
        for name in &self.checks {
            if own.contains(&name.as_str()) {
                continue;
            }
            let statuses = health
                .statuses
                .iter()
                .filter(|status| status.context == *name);
            let runs = health.check_runs.iter().filter(|run| run.name == *name);
            let mut results = statuses
                .map(|status| status.state == "success")
                .chain(runs.map(|run| {
                    run.status == "completed"
                        && matches!(run.conclusion.as_str(), "success" | "neutral" | "skipped")
                }))
                .peekable();
            if results.peek().is_none() || results.any(|passed| !passed) {
                missing.push(format!("the required check `{name}`"));
            }
        }
        missing
    }
}

impl GitHubCommitHealth {
    /// Leave out what a product published itself, so that it does not judge its own verdict.
    ///
    /// `combined_state` stays as GitHub gave it.
    pub fn without(mut self, status_context: &str, check_run_name: &str) -> Self {
        self.statuses
            .retain(|status| status.context != status_context);
        self.check_runs.retain(|run| run.name != check_run_name);
        self.count();
        self
    }

    pub(crate) fn count(&mut self) {
        let mut counts = Self::default();
        for status in &self.statuses {
            match status.state.as_str() {
                "success" => counts.successful_contexts += 1,
                "pending" => counts.pending_contexts += 1,
                "failure" | "error" => counts.failing_contexts += 1,
                _ => counts.neutral_contexts += 1,
            }
        }

        for run in &self.check_runs {
            match (run.status.as_str(), run.conclusion.as_str()) {
                ("completed", "success") => counts.successful_checks += 1,
                ("completed", "neutral" | "skipped") => counts.neutral_checks += 1,
                (
                    "completed",
                    "failure" | "timed_out" | "cancelled" | "action_required" | "startup_failure"
                    | "stale",
                ) => counts.failing_checks += 1,
                ("completed", _) => counts.neutral_checks += 1,
                _ => counts.pending_checks += 1,
            }
        }

        *self = Self {
            combined_state: std::mem::take(&mut self.combined_state),
            statuses: std::mem::take(&mut self.statuses),
            check_runs: std::mem::take(&mut self.check_runs),
            ..counts
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_product_can_leave_out_its_own_signals_only() {
        let status = |context: &str, state: &str| GitHubStatusContext {
            context: context.into(),
            state: state.into(),
            ..Default::default()
        };
        let check = |name: &str, conclusion: &str| GitHubCheckRunSummary {
            name: name.into(),
            status: "completed".into(),
            conclusion: conclusion.into(),
            ..Default::default()
        };
        let mut health = GitHubCommitHealth {
            statuses: vec![status("own/status", "pending"), status("ci", "pending")],
            check_runs: vec![check("Own", "action_required"), check("build", "failure")],
            ..Default::default()
        };
        health.count();
        assert_eq!((health.pending_contexts, health.failing_checks), (2, 2));

        let health = health.without("own/status", "Own");
        assert_eq!((health.pending_contexts, health.failing_checks), (1, 1));
        assert_eq!(health.statuses[0].context, "ci");
        assert_eq!(health.check_runs[0].name, "build");
    }
}
