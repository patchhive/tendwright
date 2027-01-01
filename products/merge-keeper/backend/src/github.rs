use anyhow::Result;
use patchhive_github_pr::{
    env_value, GitHubCheckRunRequest, GitHubCommitHealth, GitHubCommitStatusRequest,
    GitHubManagedCommentResult, GitHubMergeRequirements, GitHubPrClient, GitHubPullRequestDetail,
    GitHubPullReview, GitHubPullReviewThread,
};
use patchhive_product_core::{
    branding::append_product_signature,
    github_auth::{
        github_read_token, github_token_may_create_check_runs, github_write_token,
        github_write_token_configured,
    },
};
use reqwest::Client;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::time::{sleep, Duration};

use crate::models::{GitHubAssessmentContext, GitHubReportOutcome, MergeAssessment};
use crate::pipeline::assessment::known;

const STATUS_CONTEXT: &str = "mergekeeper/readiness";
pub const CHECK_RUN_NAME: &str = "MergeKeeper";
const COMMENT_MARKER: &str = "<!-- patchhive-mergekeeper-report -->";
const GITHUB_WRITE_TOKEN_ENV: &str = "MERGE_KEEPER_GITHUB_TOKEN_RW";
const MERGEABLE_REFRESH_ATTEMPTS: usize = 2;
const MERGEABLE_REFRESH_DELAY_MS: u64 = 900;
static REPORT_PUBLISH_VERIFIED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReportDelivery {
    Complete,
    Partial,
    Failed,
}

fn report_delivery(signal_delivered: bool, comment_delivered: bool) -> ReportDelivery {
    match (signal_delivered, comment_delivered) {
        (true, true) => ReportDelivery::Complete,
        (true, false) | (false, true) => ReportDelivery::Partial,
        (false, false) => ReportDelivery::Failed,
    }
}

/// The names of MergeKeeper's own verdict on GitHub: a status with a PAT, a check run with an App.
pub const OWN_CHECKS: [&str; 2] = [STATUS_CONTEXT, CHECK_RUN_NAME];

pub struct GitHubMergeContext {
    pub pr: GitHubPullRequestDetail,
    pub reviews: Vec<GitHubPullReview>,
    pub threads: Vec<GitHubPullReviewThread>,
    pub commit_health: GitHubCommitHealth,
    /// Only read when GitHub says that a rule blocks the pull request.
    pub requirements: Option<Result<GitHubMergeRequirements>>,
    pub diff: String,
}

pub fn github_token_configured() -> bool {
    github_read_token().is_some()
}

pub fn report_publish_configured() -> bool {
    github_write_token_configured(GITHUB_WRITE_TOKEN_ENV)
}

pub fn webhook_secret() -> Option<String> {
    env_value(&["MERGE_KEEPER_GITHUB_WEBHOOK_SECRET"])
}

pub fn webhook_secret_configured() -> bool {
    webhook_secret().is_some()
}

pub fn public_url_configured() -> bool {
    env_value(&["MERGE_KEEPER_PUBLIC_URL"]).is_some()
}

pub fn report_publish_verified() -> bool {
    REPORT_PUBLISH_VERIFIED.load(Ordering::Relaxed)
}

fn pr_client(client: &Client) -> GitHubPrClient {
    GitHubPrClient::new(client.clone(), github_read_token(), "merge-keeper/0.1")
}

/// A file as a pull request leaves it. GitHub finds a fork's commits in the base repository.
pub async fn fetch_file(
    client: &Client,
    repo: &str,
    path: &str,
    commit: &str,
) -> Result<Option<String>> {
    pr_client(client).fetch_file(repo, path, commit).await
}

fn publish_client(client: &Client) -> GitHubPrClient {
    GitHubPrClient::new(
        client.clone(),
        github_write_token(GITHUB_WRITE_TOKEN_ENV),
        "merge-keeper/0.1",
    )
}

pub async fn fetch_merge_context(
    client: &Client,
    repo: &str,
    pr_number: i64,
) -> Result<GitHubMergeContext> {
    use crate::pipeline::utils;

    let client = pr_client(client);
    let pr = fetch_pull_request_with_mergeability_refresh(&client, repo, pr_number).await?;
    let reviews = client.fetch_pull_request_reviews(repo, pr_number).await?;
    let threads = client
        .fetch_pull_request_review_threads(repo, pr_number)
        .await?;
    let commit_health = client
        .fetch_commit_health(repo, &pr.head_sha)
        .await?
        .without(STATUS_CONTEXT, CHECK_RUN_NAME);
    let posture = utils::mergeability_posture(pr.mergeable, &pr.mergeable_state);
    let requirements = if posture == utils::MergeabilityPosture::PolicyHold {
        let read = client.fetch_merge_requirements(repo, &pr.base_ref, pr_number);
        Some(read.await)
    } else {
        None
    };
    let diff = client.fetch_pull_request_diff(repo, pr_number).await?;

    Ok(GitHubMergeContext {
        pr,
        reviews,
        threads,
        commit_health,
        requirements,
        diff,
    })
}

async fn fetch_pull_request_with_mergeability_refresh(
    client: &GitHubPrClient,
    repo: &str,
    pr_number: i64,
) -> Result<GitHubPullRequestDetail> {
    let mut pr = client.fetch_pull_request(repo, pr_number).await?;
    for _ in 0..MERGEABLE_REFRESH_ATTEMPTS {
        if !mergeability_needs_refresh(&pr) {
            break;
        }
        sleep(Duration::from_millis(MERGEABLE_REFRESH_DELAY_MS)).await;
        pr = client.fetch_pull_request(repo, pr_number).await?;
    }
    Ok(pr)
}

fn mergeability_needs_refresh(pr: &GitHubPullRequestDetail) -> bool {
    pr.mergeable.is_none()
        || pr.mergeable_state.trim().is_empty()
        || pr.mergeable_state.eq_ignore_ascii_case("unknown")
}

fn details_url(assessment: &MergeAssessment) -> Option<String> {
    let base = std::env::var("MERGE_KEEPER_PUBLIC_URL").ok()?;
    let trimmed = base.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    Some(format!("{trimmed}?run={}", assessment.id))
}

fn readiness_emoji(readiness: &str) -> &'static str {
    match readiness {
        "ready" => "🟢",
        "blocked" => "🔴",
        _ => "🟡",
    }
}

fn check_conclusion(assessment: &MergeAssessment) -> &'static str {
    match assessment.readiness.as_str() {
        "ready" => "success",
        "hold" => "action_required",
        _ => "failure",
    }
}

fn commit_state(assessment: &MergeAssessment) -> &'static str {
    match assessment.readiness.as_str() {
        "ready" => "success",
        "hold" => "pending",
        _ => "failure",
    }
}

fn next_move(assessment: &MergeAssessment) -> &'static str {
    match assessment.readiness.as_str() {
        "ready" => "This PR looks merge-ready from MergeKeeper's perspective. A final human glance is still healthy, but the major merge pressure looks cleared.",
        "hold" => "This PR is not blocked outright, but MergeKeeper still sees enough open pressure that a human should pause before merging.",
        _ => "Do not merge this PR yet. MergeKeeper still sees blockers that need to clear before merge is healthy.",
    }
}

fn markdown_signals(items: &[crate::models::MergeSignal], empty: &str) -> String {
    if items.is_empty() {
        return format!("- {empty}");
    }

    items
        .iter()
        .take(6)
        .map(|signal| {
            let evidence = if signal.evidence.is_empty() {
                String::new()
            } else {
                format!(" Evidence: {}.", signal.evidence.join("; "))
            };
            format!(
                "- **{}** (`{}`): {}.{}",
                signal.label, signal.severity, signal.detail, evidence
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn count_detail(count: u32, singular: &str, plural: &str) -> Option<String> {
    if count == 0 {
        None
    } else {
        Some(format!(
            "{count} {}",
            if count == 1 { singular } else { plural }
        ))
    }
}

fn detail_suffix(parts: Vec<String>) -> String {
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(", "))
    }
}

fn cross_product_markdown(assessment: &MergeAssessment) -> String {
    let mut lines = Vec::new();

    if let Some(review_bee) = assessment.review_bee.as_ref() {
        let mut parts = Vec::new();
        if let Some(detail) = count_detail(review_bee.open_items, "open item", "open items") {
            parts.push(detail);
        }
        if let Some(detail) = count_detail(
            review_bee.actionable_threads,
            "actionable thread",
            "actionable threads",
        ) {
            parts.push(detail);
        }
        lines.push(format!(
            "- **ReviewBee** `{}`: {}{}",
            if review_bee.status.trim().is_empty() {
                "linked"
            } else {
                review_bee.status.as_str()
            },
            review_bee.summary,
            detail_suffix(parts),
        ));
    }

    if let Some(trust_gate) = assessment.trust_gate.as_ref() {
        let mut parts = Vec::new();
        if trust_gate.risk_score > 0 {
            parts.push(format!("risk {}", trust_gate.risk_score));
        }
        if let Some(detail) = count_detail(
            trust_gate.blocked_findings,
            "blocked finding",
            "blocked findings",
        ) {
            parts.push(detail);
        }
        if let Some(detail) = count_detail(
            trust_gate.warning_findings,
            "warning finding",
            "warning findings",
        ) {
            parts.push(detail);
        }
        lines.push(format!(
            "- **TrustGate** `{}`: {}{}",
            if trust_gate.recommendation.trim().is_empty() {
                "linked"
            } else {
                trust_gate.recommendation.as_str()
            },
            trust_gate.summary,
            detail_suffix(parts),
        ));
    }

    if let Some(repo_memory) = assessment.repo_memory.as_ref() {
        let mut parts = Vec::new();
        if let Some(detail) =
            count_detail(repo_memory.policy_entries, "policy entry", "policy entries")
        {
            parts.push(detail);
        }
        if let Some(detail) =
            count_detail(repo_memory.pinned_entries, "pinned entry", "pinned entries")
        {
            parts.push(detail);
        }
        lines.push(format!(
            "- **RepoMemory**: {}{}",
            repo_memory.summary,
            detail_suffix(parts),
        ));
    }

    if lines.is_empty() {
        "- No additional PatchHive context was linked for this run.".into()
    } else {
        lines.join("\n")
    }
}

fn render_comment_markdown(assessment: &MergeAssessment) -> String {
    let details_line = details_url(assessment)
        .map(|url| format!("[Open MergeKeeper details]({url})"))
        .unwrap_or_else(|| "MergeKeeper details are local to the current PatchHive host.".into());
    let github = assessment.github.as_ref();

    let markdown = format!(
        "{COMMENT_MARKER}
## {emoji} MergeKeeper: {readiness}

**Summary:** {summary}

### Snapshot
- Repo: `{repo}`
- PR: #{pr_number}
- Approvals: **{approvals}**
- Requested changes: **{changes_requested}**
- Failing checks: **{failing_checks}**
- Pending checks: **{pending_checks}**
- Actionable open threads: **{open_threads}**
- Changed files: **{changed_files}**
- Additions / deletions: **+{additions} / -{deletions}**
- Trigger: `{trigger}`

### Blockers
{blockers}

### Holds
{warnings}

### Cross-product context
{cross_product}

### Recommendation
{next_move}

{details_line}",
        emoji = readiness_emoji(&assessment.readiness),
        readiness = assessment.readiness.to_uppercase(),
        summary = assessment.summary,
        repo = assessment.repo,
        pr_number = assessment.pr_number,
        approvals = assessment.metrics.approvals,
        changes_requested = assessment.metrics.changes_requested,
        failing_checks = assessment.metrics.failing_checks,
        pending_checks = assessment.metrics.pending_checks,
        open_threads = assessment.metrics.actionable_open_threads,
        changed_files = known(assessment.metrics.changed_files),
        additions = known(assessment.metrics.additions),
        deletions = known(assessment.metrics.deletions),
        trigger = github
            .map(|value| value.trigger.as_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("manual"),
        blockers = markdown_signals(&assessment.blockers, "No hard blockers."),
        warnings = markdown_signals(&assessment.warnings, "No hold-level warnings."),
        cross_product = cross_product_markdown(assessment),
        next_move = next_move(assessment),
        details_line = details_line,
    );
    append_product_signature(&markdown, "MergeKeeper")
}

pub fn preview_assessment_outcome(
    assessment: &MergeAssessment,
    message: &str,
) -> GitHubReportOutcome {
    GitHubReportOutcome {
        attempted: false,
        delivered: false,
        method: "none".into(),
        state: "skipped".into(),
        message: message.into(),
        details: Vec::new(),
        check_url: String::new(),
        status_url: String::new(),
        comment_url: String::new(),
        comment_mode: String::new(),
        report_markdown: render_comment_markdown(assessment),
    }
}

/// Why there is nothing to publish after an event, if so.
///
/// Publishing the same verdict again helps nobody, and as a check run it can send an event
/// that leads straight back here.
async fn needless(
    client: &Client,
    assessment: &MergeAssessment,
    github: &GitHubAssessmentContext,
) -> Option<&'static str> {
    let mut last = crate::db::last_published(&assessment.repo, assessment.pr_number)?;
    let report = last.github_report.take()?;
    if report.delivered && last.created_at > assessment.created_at {
        return Some("A newer MergeKeeper verdict is already on this pull request.");
    }
    let before = last.github.take()?;
    last.id = assessment.id.clone();
    last.github = Some(github.clone());
    if !report.delivered
        || before.head_sha != github.head_sha
        || render_comment_markdown(&last) != render_comment_markdown(assessment)
    {
        return None;
    }
    // The history says it was sent. Only GitHub knows whether it is still there.
    let health = pr_client(client)
        .fetch_commit_health(&assessment.repo, &github.head_sha)
        .await
        .ok()?;
    let still_there = if report.method == "check_run" {
        let mut runs = health.check_runs.iter();
        runs.any(|run| run.name == CHECK_RUN_NAME && run.conclusion == check_conclusion(assessment))
    } else {
        let mut statuses = health.statuses.iter();
        statuses.any(|status| {
            status.context == STATUS_CONTEXT && status.state == commit_state(assessment)
        })
    };
    still_there.then_some("GitHub already shows this verdict for this commit.")
}

pub async fn publish_assessment_outcome(
    client: &Client,
    assessment: &MergeAssessment,
) -> GitHubReportOutcome {
    let Some(github) = assessment.github.as_ref() else {
        return preview_assessment_outcome(
            assessment,
            "This MergeKeeper run was not tied to a GitHub pull request.",
        );
    };

    let markdown = render_comment_markdown(assessment);
    if !report_publish_configured() {
        return GitHubReportOutcome {
            attempted: true,
            delivered: false,
            method: "none".into(),
            state: "missing_token".into(),
            message: "MERGE_KEEPER_GITHUB_TOKEN_RW is required before MergeKeeper can publish back to GitHub.".into(),
            details: vec![
                "GitHub PR assessment still works for public repos without a token.".into(),
                "Maintained PR comments and check-style signals stay disabled until a token is configured.".into(),
            ],
            check_url: String::new(),
            status_url: String::new(),
            comment_url: String::new(),
            comment_mode: String::new(),
            report_markdown: markdown,
        };
    }

    if github.trigger == "github_webhook" && github.action != "rerequested" {
        if let Some(reason) = needless(client, assessment, github).await {
            return preview_assessment_outcome(assessment, reason);
        }
    }

    let gh = publish_client(client);
    let mut details = Vec::new();
    let mut method = "none".to_string();
    let mut signal_delivered = false;
    let mut comment_delivered = false;
    let mut check_url = String::new();
    let mut status_url = String::new();
    let mut comment_url = String::new();
    let mut comment_mode = String::new();

    if github_write_token(GITHUB_WRITE_TOKEN_ENV)
        .as_deref()
        .is_some_and(github_token_may_create_check_runs)
    {
        match gh
            .create_check_run(
                &assessment.repo,
                GitHubCheckRunRequest {
                    name: CHECK_RUN_NAME.into(),
                    head_sha: github.head_sha.clone(),
                    conclusion: check_conclusion(assessment).into(),
                    external_id: assessment.id.clone(),
                    details_url: details_url(assessment),
                    title: format!("MergeKeeper: {}", assessment.readiness.to_uppercase()),
                    summary: assessment.summary.clone(),
                    text: format!(
                        "Blockers:\n{}\n\nHolds:\n{}",
                        markdown_signals(&assessment.blockers, "No hard blockers."),
                        markdown_signals(&assessment.warnings, "No hold-level warnings."),
                    ),
                },
            )
            .await
        {
            Ok(result) => {
                check_url = result.html_url;
                details.push(if check_url.is_empty() {
                    "Created a GitHub check run.".into()
                } else {
                    format!("Created GitHub check run: {check_url}")
                });
                method = "check_run".into();
                signal_delivered = true;
            }
            Err(err) => details.push(format!(
                "Check run failed, falling back to commit status: {err}"
            )),
        }
    } else {
        details.push(
            "Using a commit status because GitHub check runs require GitHub App authentication."
                .into(),
        );
    }

    if !signal_delivered {
        match gh
            .create_commit_status(
                &assessment.repo,
                GitHubCommitStatusRequest {
                    sha: github.head_sha.clone(),
                    state: commit_state(assessment).into(),
                    context: STATUS_CONTEXT.into(),
                    description: match assessment.readiness.as_str() {
                        "ready" => "MergeKeeper says this PR looks ready.".into(),
                        "hold" => "MergeKeeper sees hold-level merge pressure.".into(),
                        _ => "MergeKeeper sees blockers on this PR.".into(),
                    },
                    target_url: details_url(assessment),
                },
            )
            .await
        {
            Ok(result) => {
                status_url = result.url;
                details.push(if status_url.is_empty() {
                    "Created a commit status.".into()
                } else {
                    format!("Created commit status: {status_url}")
                });
                method = "commit_status".into();
                signal_delivered = true;
            }
            Err(err) => details.push(format!("Commit status failed: {err}")),
        }
    }

    match gh
        .upsert_issue_comment(&github.repo, github.pr_number, COMMENT_MARKER, &markdown)
        .await
    {
        Ok(GitHubManagedCommentResult { mode, html_url }) => {
            comment_mode = mode;
            comment_url = html_url.clone();
            if method == "none" {
                method = "pr_comment".into();
            }
            details.push(if html_url.is_empty() {
                format!("{} MergeKeeper PR comment.", comment_mode)
            } else {
                format!("{} MergeKeeper PR comment: {html_url}", comment_mode)
            });
            comment_delivered = true;
        }
        Err(err) => details.push(format!("PR comment upsert failed: {err}")),
    }

    let delivery = report_delivery(signal_delivered, comment_delivered);
    let delivered = delivery == ReportDelivery::Complete;
    if delivered {
        REPORT_PUBLISH_VERIFIED.store(true, Ordering::Relaxed);
    }

    GitHubReportOutcome {
        attempted: true,
        delivered,
        method,
        state: match delivery {
            ReportDelivery::Complete => assessment.readiness.clone(),
            ReportDelivery::Partial => "report_partial".into(),
            ReportDelivery::Failed => "report_failed".into(),
        },
        message: match delivery {
            ReportDelivery::Complete => "MergeKeeper published its merge-readiness call back to GitHub with a maintained PR comment and status signal.".into(),
            ReportDelivery::Partial => "MergeKeeper published only part of its GitHub report. Review the delivery details and token permissions before treating write-back as ready.".into(),
            ReportDelivery::Failed => "MergeKeeper assessed the PR but could not publish the result back to GitHub.".into(),
        },
        details,
        check_url,
        status_url,
        comment_url,
        comment_mode,
        report_markdown: markdown,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        cross_product_markdown, mergeability_needs_refresh, render_comment_markdown,
        report_delivery, ReportDelivery,
    };
    use crate::models::{
        MergeAssessment, RepoMemoryContextPreview, ReviewBeeContext, TrustGateContext,
    };
    use patchhive_github_pr::GitHubPullRequestDetail;

    #[test]
    fn report_delivery_requires_both_status_signal_and_comment() {
        assert_eq!(report_delivery(true, true), ReportDelivery::Complete);
        assert_eq!(report_delivery(true, false), ReportDelivery::Partial);
        assert_eq!(report_delivery(false, true), ReportDelivery::Partial);
        assert_eq!(report_delivery(false, false), ReportDelivery::Failed);
    }

    #[test]
    fn persisted_report_verification_requires_comment_and_status_signal_urls() {
        use crate::models::GitHubReportOutcome;

        let complete = GitHubReportOutcome {
            delivered: true,
            comment_url: "https://github.com/patchhive/example/pull/1#issuecomment-1".into(),
            status_url: "https://api.github.com/repos/patchhive/example/statuses/abc".into(),
            ..GitHubReportOutcome::default()
        };
        assert!(complete.is_complete_delivery());
        assert!(!GitHubReportOutcome {
            status_url: String::new(),
            ..complete.clone()
        }
        .is_complete_delivery());
        assert!(!GitHubReportOutcome {
            comment_url: String::new(),
            ..complete
        }
        .is_complete_delivery());
    }

    #[test]
    fn report_ends_with_linked_patchhive_signature() {
        let markdown = render_comment_markdown(&MergeAssessment::default());
        assert!(markdown.ends_with("*MergeKeeper by [PatchHive](https://github.com/patchhive)*"));
        assert!(
            markdown.contains("- Changed files: **unknown**"),
            "{markdown}"
        );
    }

    #[test]
    fn mergeability_refresh_only_waits_for_unsettled_github_state() {
        assert!(mergeability_needs_refresh(&GitHubPullRequestDetail {
            mergeable: None,
            mergeable_state: "unknown".into(),
            ..GitHubPullRequestDetail::default()
        }));
        assert!(mergeability_needs_refresh(&GitHubPullRequestDetail {
            mergeable: Some(true),
            mergeable_state: "".into(),
            ..GitHubPullRequestDetail::default()
        }));
        assert!(!mergeability_needs_refresh(&GitHubPullRequestDetail {
            mergeable: Some(true),
            mergeable_state: "clean".into(),
            ..GitHubPullRequestDetail::default()
        }));
        assert!(!mergeability_needs_refresh(&GitHubPullRequestDetail {
            mergeable: Some(false),
            mergeable_state: "dirty".into(),
            ..GitHubPullRequestDetail::default()
        }));
    }

    #[test]
    fn cross_product_markdown_suppresses_zero_value_context_counts() {
        let markdown = cross_product_markdown(&MergeAssessment {
            review_bee: Some(ReviewBeeContext {
                status: "clear".into(),
                summary: "Review follow-up looks clear.".into(),
                open_items: 0,
                actionable_threads: 0,
                ..ReviewBeeContext::default()
            }),
            trust_gate: Some(TrustGateContext {
                recommendation: "safe".into(),
                summary: "Patch stays within the current repo rules.".into(),
                risk_score: 0,
                blocked_findings: 0,
                warning_findings: 0,
                ..TrustGateContext::default()
            }),
            repo_memory: Some(RepoMemoryContextPreview {
                summary: "Repo conventions were loaded for this PR.".into(),
                policy_entries: 0,
                pinned_entries: 0,
                ..RepoMemoryContextPreview::default()
            }),
            ..MergeAssessment::default()
        });

        assert!(markdown.contains("Review follow-up looks clear."));
        assert!(markdown.contains("Patch stays within the current repo rules."));
        assert!(markdown.contains("Repo conventions were loaded for this PR."));
        assert!(!markdown.contains("0 open items"));
        assert!(!markdown.contains("0 actionable threads"));
        assert!(!markdown.contains("risk 0"));
        assert!(!markdown.contains("0 blocked findings"));
        assert!(!markdown.contains("0 warning findings"));
        assert!(!markdown.contains("0 policy entries"));
        assert!(!markdown.contains("0 pinned entries"));
    }

    #[test]
    fn cross_product_markdown_keeps_positive_context_counts() {
        let markdown = cross_product_markdown(&MergeAssessment {
            review_bee: Some(ReviewBeeContext {
                status: "attention".into(),
                summary: "Review feedback still needs follow-up.".into(),
                open_items: 2,
                actionable_threads: 1,
                ..ReviewBeeContext::default()
            }),
            trust_gate: Some(TrustGateContext {
                recommendation: "warn".into(),
                summary: "A couple of files deserve a closer look.".into(),
                risk_score: 7,
                blocked_findings: 0,
                warning_findings: 2,
                ..TrustGateContext::default()
            }),
            repo_memory: Some(RepoMemoryContextPreview {
                summary: "RepoMemory found reusable conventions.".into(),
                policy_entries: 3,
                pinned_entries: 1,
                ..RepoMemoryContextPreview::default()
            }),
            ..MergeAssessment::default()
        });

        assert!(markdown.contains("2 open items"));
        assert!(markdown.contains("1 actionable thread"));
        assert!(markdown.contains("risk 7"));
        assert!(markdown.contains("2 warning findings"));
        assert!(markdown.contains("3 policy entries"));
        assert!(markdown.contains("1 pinned entry"));
    }
}
