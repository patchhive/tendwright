// orchestrate.rs — Main fix_one orchestrator

use crate::github::repo_reaper_github_token;
use patchhive_product_core::github_auth::verify_github_token_value;
use patchhive_product_core::hivecore_policy::{
    check_repository_policy, PrReservationRequest, RepositoryPolicyDecisionRequest,
};
use patchhive_product_core::trust_gate::PublicationBlocked;
use patchhive_product_core::write_authorization::{request_pr_budget, PrBudget, ValidatedChange};
use serde_json::json;
use uuid::Uuid;

use crate::agents::{agent_generate_patch, agent_patch_retry, agent_smith_patch};
use crate::db::{
    finish_attempt, record_run_artifact, save, save_rejected_patch, start_attempt, track_pr,
    update_perf, IssueAttemptFinish, IssueAttemptStart, IssueAttemptStatus, RejectedPatchRecord,
    RunArtifactInput,
};
use crate::ending::ISSUE_CLOSED;
use crate::failed_issues::issue_version;
use crate::github::{
    gh_check_duplicate, gh_find_open_linked_pr, gh_get, gh_upsert_repo_reaper_issue_comment,
    OpenLinkedPr,
};

use super::context::{clone_issue_repo, load_enriched_issue_context, select_code_context};
use super::memory::{submit_smith_rejection_candidate, SmithRejectionCandidateInput};
use super::patch::{
    apply_patch_with_self_heal, publish_pull_request, PatchSelfHealInput, PullRequestPublishInput,
};
use super::sse::{alog, astatus, on_issue, sse_ev};
use super::types::{
    build_attempt_target, build_issue_scope, cancelled, cfg, cleanup_work_path, pick_fix_agents,
    AttemptFinisher, FixIssueJob, IssueScope, SmithReviewOutcome,
};

fn artifact(
    run_id: &str,
    attempt_id: &str,
    phase: &str,
    kind: &str,
    status: &str,
    message: &str,
    metadata: serde_json::Value,
) {
    if let Err(error) = record_run_artifact(RunArtifactInput {
        run_id,
        attempt_id: Some(attempt_id),
        phase,
        kind,
        status,
        message,
        metadata: Some(&metadata),
    }) {
        tracing::warn!(
            run_id,
            attempt_id,
            kind,
            "could not persist run artifact: {error:#}"
        );
    }
}

/// What FailGuard learned from a rejected patch. RepoMemory keeps the lesson itself, and a person
/// decides there what comes of it.
fn failguard_lesson(
    issue: &serde_json::Value,
    answer: &patchhive_product_core::repo_memory::FailGuardCandidateResponse,
) -> serde_json::Value {
    let candidate = &answer.candidate;
    json!({
        "issue": { "id": issue["id"], "repo": issue["repo"], "number": issue["number"] },
        "candidate_id": candidate["id"],
        "title": candidate["title"],
        "lesson": candidate["lesson"],
        "prevention": candidate["prevention"],
        "status": candidate["status"],
        "occurrence_count": candidate["occurrence_count"],
        "message": answer.message,
    })
}

fn compact_no_change_detail(test: &crate::git_ops::TestResult) -> String {
    if test.passed() {
        return "No commit-ready diff remained after patch review and validation.".to_string();
    }

    let output = test.output.trim();
    if output.is_empty() {
        return format!(
            "No commit-ready diff remained after validation/retry. Last test runner `{}` failed without output.",
            test.runner
        );
    }

    let excerpt = output.chars().take(500).collect::<String>();
    let suffix = if output.chars().count() > 500 {
        "..."
    } else {
        ""
    };
    format!(
        "No commit-ready diff remained after validation/retry. Last test runner `{}` reported: {excerpt}{suffix}",
        test.runner
    )
}

fn should_retry_test_failure(test: &crate::git_ops::TestResult) -> bool {
    test.status.should_retry()
}

fn test_log_label(test: &crate::git_ops::TestResult) -> &'static str {
    match test.status {
        patchhive_product_core::validation::TestExecutionStatus::Passed => "passed",
        patchhive_product_core::validation::TestExecutionStatus::Failed => "failed",
        patchhive_product_core::validation::TestExecutionStatus::Disabled => "disabled",
        patchhive_product_core::validation::TestExecutionStatus::Skipped => "skipped",
    }
}

fn truncate_public(value: &str, max_chars: usize) -> String {
    let trimmed = value.trim();
    let mut out = trimmed.chars().take(max_chars).collect::<String>();
    if trimmed.chars().count() > max_chars {
        out.push_str("...");
    }
    out
}

fn issue_fixability_line(issue: &serde_json::Value) -> String {
    let score = issue["fixability_score"].as_i64().unwrap_or(50);
    let reason = issue["fixability_reason"].as_str().unwrap_or("").trim();
    if reason.is_empty() {
        format!("**Fixability:** {score}/100")
    } else {
        format!(
            "**Fixability:** {score}/100 - {}",
            truncate_public(reason, 220)
        )
    }
}

fn public_hold_reason(reason: &str) -> String {
    if let Some(confidence) = reason.strip_prefix("confidence_") {
        return format!(
            "Smith review held the patch at {confidence}% confidence, below the configured release threshold."
        );
    }
    match reason {
        "cancelled" => "The run was cancelled before RepoReaper could finish this attempt.".to_string(),
        "duplicate" => "An existing PatchHive branch or pull request already appears to cover this issue.".to_string(),
        "existing_pr" => "An existing open pull request is already linked to this issue, so RepoReaper will not compete with it.".to_string(),
        ISSUE_CLOSED => "The issue was closed while RepoReaper worked on it, so no pull request was opened.".to_string(),
        "linked_pr_check_failed" => "RepoReaper could not verify whether this issue already has an open linked pull request, so it held the attempt instead of risking a duplicate PR.".to_string(),
        "no_changes" => "RepoReaper did not end with a commit-ready diff, so it did not open an empty pull request.".to_string(),
        "no_patch" => "RepoReaper could not produce a concrete patch for this issue from the available context.".to_string(),
        "patch_error" => "RepoReaper generated a candidate patch, but it could not apply cleanly enough to open a pull request.".to_string(),
        "smith_patch_error" => "The review corrected the candidate patch, but the corrected patch could not be applied.".to_string(),
        "suite_policy_blocked" => "HiveCore repository policy blocked automation for this repository.".to_string(),
        "repository_policy_blocked" => "The owner opted out, this install's policy blocks the repository, or there is no recent opt-out list.".to_string(),
        "suite_policy_unavailable" => "HiveCore policy was configured but unavailable, so RepoReaper failed closed before repository automation.".to_string(),
        "pr_budget_denied" => "HiveCore denied PR capacity because a product or suite budget is full.".to_string(),
        REVIEW_UNAVAILABLE => "The review that every patch needs was not possible, so RepoReaper wrote no patch.".to_string(),
        "pr_limit_reached" => "This owner already has as many open pull requests from RepoReaper as this install allows.".to_string(),
        "pr_budget_unavailable" => "HiveCore PR budgeting was configured but unavailable, so RepoReaper did not open an unbudgeted pull request.".to_string(),
        other => format!("RepoReaper held this issue before PR delivery: {other}."),
    }
}

fn existing_pr_detail(pr: &OpenLinkedPr) -> String {
    format!(
        "{}. RepoReaper will not open another pull request for an issue that already has active PR coverage.",
        pr.detail()
    )
}

fn issue_comment_attempting(issue: &serde_json::Value, run_id: &str, attempt_id: &str) -> String {
    format!(
        "🔱 **RepoReaper by [PatchHive](https://github.com/patchhive)** is working on this issue.\n\n\
        **Status:** attempting fix\n\
        **Run:** `{run_id}`\n\
        **Attempt:** `{attempt_id}`\n\
        {}\n\n\
        RepoReaper will update this managed comment with the final outcome. It opens a pull request only if it produces a commit-ready diff.",
        issue_fixability_line(issue),
    )
}

fn issue_comment_held(
    issue: &serde_json::Value,
    run_id: &str,
    attempt_id: &str,
    reason: &str,
) -> String {
    format!(
        "🔱 **RepoReaper by [PatchHive](https://github.com/patchhive)** checked this issue.\n\n\
        **Status:** held - no pull request opened\n\
        **Run:** `{run_id}`\n\
        **Attempt:** `{attempt_id}`\n\
        {}\n\
        **Reason:** {}",
        issue_fixability_line(issue),
        public_hold_reason(reason),
    )
}

fn issue_comment_error(issue: &serde_json::Value, run_id: &str, attempt_id: &str) -> String {
    format!(
        "🔱 **RepoReaper by [PatchHive](https://github.com/patchhive)** checked this issue.\n\n\
        **Status:** error - no pull request opened\n\
        **Run:** `{run_id}`\n\
        **Attempt:** `{attempt_id}`\n\
        {}\n\
        **Reason:** RepoReaper hit an execution error before PR delivery. The run was stopped instead of opening an unsafe or empty pull request.",
        issue_fixability_line(issue),
    )
}

fn issue_comment_fixed(
    issue: &serde_json::Value,
    run_id: &str,
    attempt_id: &str,
    pr_number: i64,
    pr_url: &str,
    test: &crate::git_ops::TestResult,
) -> String {
    let test_line = if test.passed() {
        "Validation tests passed."
    } else {
        "Validation tests were not proven safe/passing here, so the pull request requires review."
    };
    format!(
        "🔱 **RepoReaper by [PatchHive](https://github.com/patchhive)** produced a candidate fix for this issue.\n\n\
        **Status:** pull request opened\n\
        **Pull request:** [#{pr_number}]({pr_url})\n\
        **Run:** `{run_id}`\n\
        **Attempt:** `{attempt_id}`\n\
        {}\n\
        **Validation:** {test_line}",
        issue_fixability_line(issue),
    )
}

async fn update_issue_status_comment(
    http: &reqwest::Client,
    _issue: &serde_json::Value,
    scope: &IssueScope,
    bot_token: &str,
    body: String,
) {
    if bot_token.trim().is_empty() {
        tracing::warn!(
            "RepoReaper skipped managed issue comment for {}/{} because bot token is empty",
            scope.repo,
            scope.issue_num
        );
        return;
    }
    if let Err(error) =
        gh_upsert_repo_reaper_issue_comment(http, &scope.repo, scope.issue_num, &body, bot_token)
            .await
    {
        tracing::warn!(
            "RepoReaper managed issue comment update failed for {}/{}: {error:#}",
            scope.repo,
            scope.issue_num
        );
    }
}

const REVIEW_UNAVAILABLE: &str = "review_unavailable";

/// End an attempt before its patch is paid for, because no patch could be published now.
async fn hold_without_review(
    run_id: &str,
    attempt_id: &str,
    finisher: &AttemptFinisher<'_>,
    cost: f64,
    error: anyhow::Error,
) {
    let detail = format!("No patch was written, because no review is possible now: {error:#}");
    artifact(
        run_id,
        attempt_id,
        "policy",
        "review.unavailable",
        "blocked",
        &detail,
        json!({}),
    );
    finisher
        .skipped_with_error(REVIEW_UNAVAILABLE, Some(&detail), cost, None, 0)
        .await;
}

/// Whether somebody already works on the issue.
enum Covered {
    By(OpenLinkedPr),
    /// An open pull request or a pushed branch of the bot.
    ByUs,
    No,
}

pub async fn fix_one(job: FixIssueJob) {
    let issue = job.issue.clone();
    on_issue(&issue, work_on(job)).await;
}

async fn work_on(job: FixIssueJob) {
    let FixIssueJob {
        issue,
        idx,
        context,
    } = job;
    let agents_pool = context.agents;
    let sem = context.sem;
    let process_sem = context.process_sem;
    let params = context.params;
    let tx = context.tx;
    let http = context.http;

    let Ok(_permit) = sem.acquire().await else {
        tracing::warn!("RepoReaper fix worker semaphore closed before issue execution");
        return;
    };
    let _process_permit = match process_sem.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(tokio::sync::TryAcquireError::NoPermits) => {
            let _ = tx
                .send(sse_ev(
                    "capacity",
                    json!({"status":"waiting","message":"Process worker capacity is full; this issue is queued"}),
                ))
                .await;
            match process_sem.acquire_owned().await {
                Ok(permit) => permit,
                Err(_) => {
                    tracing::warn!(
                        "RepoReaper process worker semaphore closed before issue execution"
                    );
                    return;
                }
            }
        }
        Err(tokio::sync::TryAcquireError::Closed) => {
            tracing::warn!("RepoReaper process worker semaphore closed before issue execution");
            return;
        }
    };
    if cancelled(&params) {
        return;
    }

    let agents = match pick_fix_agents(
        idx,
        &agents_pool.judges,
        &agents_pool.reapers,
        &agents_pool.smiths,
        &agents_pool.gatekeepers,
    ) {
        Ok(a) => a,
        Err(e) => {
            tracing::error!("Cannot pick fix agents: {e:#}");
            return;
        }
    };
    let scope = build_issue_scope(&issue);
    let attempt_target = build_attempt_target(&issue);
    let attempt_id = Uuid::new_v4().to_string()[..12].to_string();
    let t_start = std::time::Instant::now();
    let mut attempt_finisher = AttemptFinisher {
        tx: &tx,
        issue: &issue,
        attempt_id: &attempt_id,
        started_at: &t_start,
        work_path: &scope.work_path,
        issue_version: None,
    };
    let mut cost = 0.0f64;
    // Nothing can be saved about an attempt without its start, so it must not go on then.
    let start = || async {
        let what = format!(
            "an attempt on {}#{}, so it is not made",
            scope.repo, scope.issue_num
        );
        let start = || {
            start_attempt(IssueAttemptStart {
                attempt_id: &attempt_id,
                run_id: &params.run_id,
                target: &attempt_target,
                reaper_agent: &agents.reaper.name,
                smith_agent: agents.smith.as_ref().map(|smith| smith.name.as_str()),
                gatekeeper_agent: &agents.gatekeeper.name,
            })
        };
        let started = save(&what, start).await.is_ok();
        if !started {
            let message = format!("Could not save {what}");
            let _ = tx.send(alog(&agents.reaper, &message, "error")).await;
            let result = json!({"id":issue["id"],"status":"error"});
            let _ = tx.send(sse_ev("issue_result", result)).await;
        }
        started
    };

    let bot_token = agents
        .reaper
        .bot_token
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(repo_reaper_github_token)
        .unwrap_or_default()
        .trim()
        .to_string();
    let bot_user = agents
        .reaper
        .bot_user
        .clone()
        .unwrap_or_else(|| cfg("BOT_GITHUB_USER"));

    if let Some(reason) = crate::db::github_write_refusal(&http, &scope.repo).await {
        if !start().await {
            return;
        }
        artifact(
            &params.run_id,
            &attempt_id,
            "policy",
            "repository.write_refused",
            "blocked",
            &reason,
            json!({"repo": scope.repo}),
        );
        attempt_finisher
            .skipped_with_error("repository_policy_blocked", Some(&reason), cost, None, 0)
            .await;
        return;
    }

    let repository_policy = match check_repository_policy(
        &http,
        &RepositoryPolicyDecisionRequest {
            repository: scope.repo.clone(),
            product: "repo-reaper".into(),
            operation: "repo_automation".into(),
        },
    )
    .await
    {
        Ok(Some(decision)) if !decision.allowed() => {
            if !start().await {
                return;
            }
            artifact(
                &params.run_id,
                &attempt_id,
                "policy",
                "hivecore.repository.blocked",
                "blocked",
                &decision.reason,
                json!({"repo": scope.repo, "policy": decision}),
            );
            attempt_finisher
                .skipped_with_error(
                    "suite_policy_blocked",
                    Some(&decision.reason),
                    cost,
                    None,
                    0,
                )
                .await;
            return;
        }
        Ok(Some(decision)) => Some(decision),
        Ok(None) => None,
        Err(error) => {
            let detail = format!("HiveCore repository policy check failed: {error}");
            if !start().await {
                return;
            }
            artifact(
                &params.run_id,
                &attempt_id,
                "policy",
                "hivecore.repository.unavailable",
                "blocked",
                &detail,
                json!({"repo": scope.repo}),
            );
            attempt_finisher
                .skipped_with_error("suite_policy_unavailable", Some(&detail), cost, None, 0)
                .await;
            return;
        }
    };
    let repository_trusted = repository_policy
        .as_ref()
        .map(|decision| decision.trusted)
        .unwrap_or(false);

    // The review may have stopped since the run began, and a patch costs money.
    if let Err(error) = crate::review::prove_possible(&http).await {
        if start().await {
            hold_without_review(&params.run_id, &attempt_id, &attempt_finisher, cost, error).await;
        }
        return;
    }

    let place = match crate::pr_limit::claim(&http, &scope.repo).await {
        Ok(place) => place,
        Err(reason) => {
            if !start().await {
                return;
            }
            artifact(
                &params.run_id,
                &attempt_id,
                "policy",
                "pr_limit.reached",
                "blocked",
                &reason,
                json!({"repo": scope.repo}),
            );
            attempt_finisher
                .skipped_with_error("pr_limit_reached", Some(&reason), cost, None, 0)
                .await;
            return;
        }
    };

    let covered = async {
        let issue_url = issue["url"].as_str().unwrap_or("");
        let token = Some(bot_token.as_str());
        let linked =
            gh_find_open_linked_pr(&http, &scope.repo, scope.issue_num, issue_url, token).await?;
        Ok::<_, anyhow::Error>(match linked {
            Some(pr) => Covered::By(pr),
            None if gh_check_duplicate(&http, &scope.repo, &scope.branch, &bot_user, token)
                .await? =>
            {
                Covered::ByUs
            }
            None => Covered::No,
        })
    }
    .await;
    match covered {
        Ok(Covered::By(pr)) => {
            let detail = existing_pr_detail(&pr);
            if !start().await {
                return;
            }
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_held(&issue, &params.run_id, &attempt_id, "existing_pr"),
            )
            .await;
            let _ = tx
                .send(alog(
                    &agents.reaper,
                    &format!("[#{}] Existing open linked PR — skipping", scope.issue_num),
                    "warn",
                ))
                .await;
            attempt_finisher
                .skipped_with_error("existing_pr", Some(&detail), cost, None, 0)
                .await;
            return;
        }
        Ok(Covered::ByUs) => {
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_held(&issue, &params.run_id, &attempt_id, "duplicate"),
            )
            .await;
            let _ = tx
                .send(alog(
                    &agents.reaper,
                    &format!("[#{}] Branch/PR exists — skipping", scope.issue_num),
                    "warn",
                ))
                .await;
            let _ = tx
                .send(sse_ev(
                    "issue_result",
                    json!({"id":issue["id"],"status":"skipped","reason":"duplicate"}),
                ))
                .await;
            return;
        }
        Ok(Covered::No) => {}
        Err(error) => {
            let detail = format!(
                "Could not verify that no pull request or branch exists for this issue: {error}"
            );
            if !start().await {
                return;
            }
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_held(
                    &issue,
                    &params.run_id,
                    &attempt_id,
                    "linked_pr_check_failed",
                ),
            )
            .await;
            let _ = tx
                .send(alog(
                    &agents.reaper,
                    &format!("[#{}] Linked PR check failed — skipping", scope.issue_num),
                    "warn",
                ))
                .await;
            attempt_finisher
                .skipped_with_error("linked_pr_check_failed", Some(&detail), cost, None, 0)
                .await;
            return;
        }
    }

    let _ = tx
        .send(sse_ev(
            "issue_assign",
            json!({
                "id": issue["id"],
                "score": issue["fixability_score"],
                "reaper": agents.reaper.id,
                "judge": agents.judge.as_ref().map(|judge| judge.id.as_str()),
                "smith": agents.smith.as_ref().map(|smith| smith.id.as_str()),
                "gatekeeper": agents.gatekeeper.id,
            }),
        ))
        .await;

    if !start().await {
        return;
    }
    if let Some(decision) = &repository_policy {
        artifact(
            &params.run_id,
            &attempt_id,
            "policy",
            "hivecore.repository.allowed",
            "succeeded",
            &decision.reason,
            json!({"repo": scope.repo, "policy": decision}),
        );
    }
    update_issue_status_comment(
        &http,
        &issue,
        &scope,
        &bot_token,
        issue_comment_attempting(&issue, &params.run_id, &attempt_id),
    )
    .await;
    // Before the AI reads the comments, so that anything said after this counts as a change.
    attempt_finisher.issue_version = async {
        let bot = verify_github_token_value(&http, &bot_token).await?.login;
        issue_version(&http, &issue, &bot, Some(&bot_token)).await
    }
    .await
    .inspect_err(|error| tracing::warn!("could not read what {} says: {error:#}", scope.repo))
    .ok();

    // Between two steps of the attempt: end it here if the run was stopped.
    let stopped = async |cost: f64, patch: Option<&str>, confidence: i32| {
        if !cancelled(&params) {
            return false;
        }
        update_issue_status_comment(
            &http,
            &issue,
            &scope,
            &bot_token,
            issue_comment_held(&issue, &params.run_id, &attempt_id, "cancelled"),
        )
        .await;
        attempt_finisher
            .skipped("cancelled", cost, patch, confidence)
            .await;
        true
    };

    let issue_ctx = match clone_issue_repo(
        &http,
        &tx,
        &issue,
        &scope,
        &agents.reaper,
        &bot_token,
        &bot_user,
    )
    .await
    {
        Ok(context) => context,
        Err(e) => {
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_error(&issue, &params.run_id, &attempt_id),
            )
            .await;
            attempt_finisher.error(&e.to_string(), cost, 0).await;
            return;
        }
    };

    if stopped(cost, None, 0).await {
        return;
    }

    let (code_selection, selection_cost) =
        select_code_context(&http, &tx, &issue, &scope, agents.judge.as_ref()).await;
    cost += selection_cost;
    let enriched_issue_ctx = load_enriched_issue_context(
        &http,
        &tx,
        &issue,
        &agents.reaper,
        &code_selection.selected_files,
        &issue_ctx,
    )
    .await;
    let enriched_issue_ctx = match enriched_issue_ctx {
        Ok(context) => context,
        Err(error) => {
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_held(&issue, &params.run_id, &attempt_id, REVIEW_UNAVAILABLE),
            )
            .await;
            hold_without_review(&params.run_id, &attempt_id, &attempt_finisher, cost, error).await;
            return;
        }
    };

    if stopped(cost, None, 0).await {
        return;
    }

    let _ = tx
        .send(astatus(
            &agents.reaper.id,
            "working",
            &format!("Reaping #{}", scope.issue_num),
        ))
        .await;
    let patch_result = agent_generate_patch(
        &http,
        issue["title"].as_str().unwrap_or(""),
        issue["body"].as_str().unwrap_or(""),
        &code_selection.codebase,
        &enriched_issue_ctx,
        &agents.reaper,
    )
    .await;

    let (result, patch_cost) = match patch_result {
        Ok(result) => result,
        Err(e) => {
            let error = e.to_string();
            artifact(
                &params.run_id,
                &attempt_id,
                "patch",
                "agent.patch.failed",
                "failed",
                &error,
                json!({"agent": agents.reaper.name}),
            );
            let _ = tx
                .send(alog(
                    &agents.reaper,
                    &format!("Patch generation error: {error}"),
                    "error",
                ))
                .await;
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_held(&issue, &params.run_id, &attempt_id, "patch_error"),
            )
            .await;
            attempt_finisher
                .skipped_with_error("patch_error", Some(&error), cost, None, 0)
                .await;
            return;
        }
    };
    cost += patch_cost;
    artifact(
        &params.run_id,
        &attempt_id,
        "patch",
        "agent.patch.generated",
        if result.patch.is_some() {
            "succeeded"
        } else {
            "skipped"
        },
        &result.explanation,
        json!({
            "agent": agents.reaper.name,
            "confidence": result.confidence,
            "files_changed": result.files_changed,
            "patch_present": result.patch.is_some(),
        }),
    );

    if result
        .patch
        .as_deref()
        .map(|patch| patch.trim().is_empty())
        .unwrap_or(true)
    {
        let explanation = result.explanation.trim().to_string();
        let _ = tx
            .send(alog(
                &agents.reaper,
                &format!("No patch: {explanation}"),
                "warn",
            ))
            .await;
        update_issue_status_comment(
            &http,
            &issue,
            &scope,
            &bot_token,
            issue_comment_held(&issue, &params.run_id, &attempt_id, "no_patch"),
        )
        .await;
        attempt_finisher
            .skipped_with_error(
                "no_patch",
                if explanation.is_empty() {
                    None
                } else {
                    Some(&explanation)
                },
                cost,
                None,
                0,
            )
            .await;
        return;
    }

    let mut confidence = result.confidence;
    let _ = tx
        .send(alog(
            &agents.reaper,
            &format!(
                "Patch forged: {} (confidence: {}/100)",
                result.explanation, confidence
            ),
            "success",
        ))
        .await;
    let _ = tx
        .send(sse_ev(
            "issue_confidence",
            json!({"id":issue["id"],"confidence":confidence}),
        ))
        .await;

    let mut result = match apply_patch_with_self_heal(
        &http,
        &tx,
        PatchSelfHealInput {
            issue: &issue,
            scope: &scope,
            reaper: &agents.reaper,
            codebase: &code_selection.codebase,
            enriched_issue_ctx: &enriched_issue_ctx,
            result,
        },
        &mut cost,
    )
    .await
    {
        Ok(result) => {
            artifact(
                &params.run_id,
                &attempt_id,
                "apply",
                "patch.applied",
                "succeeded",
                "Generated patch applied to the disposable worktree",
                json!({"self_heal_available": true}),
            );
            result
        }
        Err(reason) => {
            artifact(
                &params.run_id,
                &attempt_id,
                "apply",
                "patch.apply_failed",
                "failed",
                &reason,
                json!({}),
            );
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_held(&issue, &params.run_id, &attempt_id, "patch_error"),
            )
            .await;
            attempt_finisher
                .skipped_with_error("patch_error", Some(&reason), cost, None, 0)
                .await;
            return;
        }
    };
    let _ = tx.send(astatus(&agents.reaper.id, "idle", "")).await;

    match crate::git_ops::has_changes(&scope.work_path).await {
        Ok(true) => {}
        Ok(false) => {
            let _ = tx
                .send(alog(
                    &agents.reaper,
                    "Patch applied but produced no file changes — skipping PR",
                    "warn",
                ))
                .await;
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_held(&issue, &params.run_id, &attempt_id, "no_changes"),
            )
            .await;
            attempt_finisher
                .skipped("no_changes", cost, result.patch.as_deref(), confidence)
                .await;
            return;
        }
        Err(e) => {
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_error(&issue, &params.run_id, &attempt_id),
            )
            .await;
            attempt_finisher
                .error(
                    &format!("Could not inspect patch changes: {e}"),
                    cost,
                    confidence,
                )
                .await;
            return;
        }
    }

    let mut smith_review = SmithReviewOutcome {
        final_patch: result.patch.as_deref().unwrap_or("").to_string(),
        smith_note: String::new(),
    };

    let Some(ref smith) = agents.smith else {
        update_issue_status_comment(
            &http,
            &issue,
            &scope,
            &bot_token,
            issue_comment_held(&issue, &params.run_id, &attempt_id, "smith_unavailable"),
        )
        .await;
        attempt_finisher
            .skipped(
                "smith_unavailable",
                cost,
                Some(&smith_review.final_patch),
                confidence,
            )
            .await;
        cleanup_work_path(&scope.work_path).await;
        return;
    };

    {
        if stopped(cost, Some(&smith_review.final_patch), confidence).await {
            return;
        }
        let _ = tx
            .send(astatus(
                &smith.id,
                "working",
                &format!("Smithing #{}", scope.issue_num),
            ))
            .await;
        match agent_smith_patch(
            &http,
            issue["title"].as_str().unwrap_or(""),
            &smith_review.final_patch,
            &result.explanation,
            smith,
        )
        .await
        {
            Ok((rev, rc)) => {
                cost += rc;
                let sconf = rev.confidence;
                let approved = rev.approved;
                let feedback = rev.feedback;
                artifact(
                    &params.run_id,
                    &attempt_id,
                    "smith",
                    "smith.reviewed",
                    if approved { "succeeded" } else { "rejected" },
                    &feedback,
                    json!({"agent": smith.name, "confidence": sconf, "approved": approved}),
                );

                let _ = tx
                    .send(alog(
                        smith,
                        &format!("{sconf}% — {feedback}"),
                        if approved { "success" } else { "warn" },
                    ))
                    .await;

                if let Some(improved_patch) = rev
                    .improved_patch
                    .as_deref()
                    .filter(|value| !value.is_empty())
                {
                    smith_review.final_patch = improved_patch.to_string();
                }
                smith_review.smith_note =
                    format!("\n\n### Smith Review\n{feedback} (confidence: {sconf}%)");

                if !approved || sconf < params.min_conf {
                    let _ = tx
                        .send(alog(
                            smith,
                            &format!("Confidence {sconf}% < {}% — rejected", params.min_conf),
                            "warn",
                        ))
                        .await;
                    let rejection_id = Uuid::new_v4().to_string()[..12].to_string();
                    let rejection_reason = if approved {
                        format!("confidence_{sconf}")
                    } else {
                        "smith_rejected".to_string()
                    };
                    let _ = save("a rejected patch", || {
                        save_rejected_patch(RejectedPatchRecord {
                            id: &rejection_id,
                            run_id: &params.run_id,
                            repo: &scope.repo,
                            issue_number: scope.issue_num,
                            issue_title: issue["title"].as_str().unwrap_or(""),
                            reason: &rejection_reason,
                            feedback: &feedback,
                            confidence: sconf,
                            diff: &smith_review.final_patch,
                        })
                    })
                    .await;
                    match submit_smith_rejection_candidate(
                        &http,
                        SmithRejectionCandidateInput {
                            issue: &issue,
                            scope: &scope,
                            selected_files: &code_selection.selected_files,
                            patch_diff: &smith_review.final_patch,
                            feedback: &feedback,
                            smith_confidence: sconf,
                            min_confidence: params.min_conf,
                            run_id: &params.run_id,
                        },
                    )
                    .await
                    {
                        Ok(Some(answer)) => {
                            let _ = tx.send(alog(smith, &answer.message, "info")).await;
                            let lesson = failguard_lesson(&issue, &answer);
                            artifact(
                                &params.run_id,
                                &attempt_id,
                                "failguard",
                                "failguard.candidate",
                                "recorded",
                                &answer.message,
                                lesson.clone(),
                            );
                            let _ = tx.send(sse_ev("failguard_lesson", lesson)).await;
                        }
                        Ok(None) => {}
                        Err(e) => {
                            let _ = tx
                                .send(alog(
                                    smith,
                                    &format!("FailGuard candidate submission skipped: {e}"),
                                    "warn",
                                ))
                                .await;
                        }
                    }
                    let _ = tx
                        .send(sse_ev(
                            "issue_result",
                            json!({
                                "id": issue["id"],
                                "status": "rejected",
                                "reason": rejection_reason,
                                "feedback": feedback,
                                "confidence": sconf,
                            }),
                        ))
                        .await;
                    let skip_reason = rejection_reason;
                    update_issue_status_comment(
                        &http,
                        &issue,
                        &scope,
                        &bot_token,
                        issue_comment_held(&issue, &params.run_id, &attempt_id, &skip_reason),
                    )
                    .await;
                    let _ = save(
                        &format!("rejected attempt {attempt_id}, ${cost:.4}"),
                        || {
                            finish_attempt(IssueAttemptFinish {
                                attempt_id: &attempt_id,
                                status: IssueAttemptStatus::Skipped,
                                pr_url: None,
                                pr_number: None,
                                cost_usd: cost,
                                patch_diff: Some(&smith_review.final_patch),
                                error_msg: None,
                                skip_reason: Some(&skip_reason),
                                duration_seconds: Some(t_start.elapsed().as_secs_f64()),
                                confidence: sconf,
                            })
                        },
                    )
                    .await;
                    attempt_finisher.remember_failure(&skip_reason).await;
                    let _ = tx.send(astatus(&smith.id, "idle", "")).await;
                    cleanup_work_path(&scope.work_path).await;
                    return;
                }
                confidence = confidence.min(sconf);
                if smith_review.final_patch != result.patch.as_deref().unwrap_or("") {
                    let _ = crate::git_ops::git_reset(&scope.work_path).await;
                    let (applied, error) =
                        crate::git_ops::apply_patch(&scope.work_path, &smith_review.final_patch)
                            .await;
                    if !applied {
                        update_issue_status_comment(
                            &http,
                            &issue,
                            &scope,
                            &bot_token,
                            issue_comment_held(
                                &issue,
                                &params.run_id,
                                &attempt_id,
                                "smith_patch_error",
                            ),
                        )
                        .await;
                        attempt_finisher
                            .skipped_with_error(
                                "smith_patch_error",
                                Some(&error),
                                cost,
                                Some(&smith_review.final_patch),
                                confidence,
                            )
                            .await;
                        return;
                    }
                }
            }
            Err(e) => {
                artifact(
                    &params.run_id,
                    &attempt_id,
                    "smith",
                    "smith.review_failed",
                    "failed",
                    &e.to_string(),
                    json!({"agent": smith.name}),
                );
                let _ = tx
                    .send(alog(
                        smith,
                        &format!("Smith review failed; patch held: {e}"),
                        "warn",
                    ))
                    .await;
                update_issue_status_comment(
                    &http,
                    &issue,
                    &scope,
                    &bot_token,
                    issue_comment_held(&issue, &params.run_id, &attempt_id, "smith_review_failed"),
                )
                .await;
                attempt_finisher
                    .skipped(
                        "smith_review_failed",
                        cost,
                        Some(&smith_review.final_patch),
                        confidence,
                    )
                    .await;
                let _ = tx.send(astatus(&smith.id, "idle", "")).await;
                cleanup_work_path(&scope.work_path).await;
                return;
            }
        }
        let _ = tx.send(astatus(&smith.id, "idle", "")).await;
    }

    if stopped(cost, Some(&smith_review.final_patch), confidence).await {
        return;
    }

    let _ = tx
        .send(astatus(
            &agents.gatekeeper.id,
            "working",
            &format!("Testing #{}", scope.issue_num),
        ))
        .await;
    let mut test = crate::git_ops::run_tests(&scope.work_path, repository_trusted).await;
    artifact(
        &params.run_id,
        &attempt_id,
        "validate",
        "test.initial",
        test.status.as_str(),
        &test.output,
        json!({"runner": test.runner, "status": test.status.as_str()}),
    );
    let _ = tx
        .send(alog(
            &agents.gatekeeper,
            &format!("Tests via {} {}", test.runner, test_log_label(&test)),
            if test.passed() {
                "success"
            } else if should_retry_test_failure(&test) {
                "warn"
            } else {
                "info"
            },
        ))
        .await;

    // The checkout no longer holds the reviewed patch, because a retry was going to replace it.
    let mut replaced = false;
    for retry in 0..params.retry_count {
        if !should_retry_test_failure(&test) {
            if !test.passed() && retry == 0 {
                let _ = tx
                    .send(alog(
                        &agents.gatekeeper,
                        "Validation did not run tests in a trusted sandbox - preserving patch for PR review",
                        "info",
                    ))
                    .await;
            }
            break;
        }
        let _ = tx
            .send(alog(
                &agents.reaper,
                &format!(
                    "Test failure → retry {} of {}",
                    retry + 1,
                    params.retry_count
                ),
                "warn",
            ))
            .await;
        let _ = tx
            .send(astatus(
                &agents.reaper.id,
                "working",
                &format!("Retry #{}", scope.issue_num),
            ))
            .await;
        let _ = crate::git_ops::git_reset(&scope.work_path).await;
        replaced = true;
        match agent_patch_retry(
            &http,
            issue["title"].as_str().unwrap_or(""),
            issue["body"].as_str().unwrap_or(""),
            &code_selection.codebase,
            &smith_review.final_patch,
            &format!("Test failure:\n{}\n\n{}", test.output, enriched_issue_ctx),
            &agents.reaper,
        )
        .await
        {
            Ok((retry_result, retry_cost)) => {
                cost += retry_cost;
                if let Some(retry_patch) = retry_result.patch {
                    let (applied, _) =
                        crate::git_ops::apply_patch(&scope.work_path, &retry_patch).await;
                    if applied {
                        let mut reviewed_patch = retry_patch;
                        if let Some(smith) = agents.smith.as_ref() {
                            match agent_smith_patch(
                                &http,
                                issue["title"].as_str().unwrap_or(""),
                                &reviewed_patch,
                                &retry_result.explanation,
                                smith,
                            )
                            .await
                            {
                                Ok((review, review_cost)) => {
                                    cost += review_cost;
                                    artifact(
                                        &params.run_id,
                                        &attempt_id,
                                        "smith",
                                        "smith.retry_reviewed",
                                        if review.approved {
                                            "succeeded"
                                        } else {
                                            "rejected"
                                        },
                                        &review.feedback,
                                        json!({
                                            "agent": smith.name,
                                            "confidence": review.confidence,
                                            "approved": review.approved,
                                            "retry": retry + 1,
                                        }),
                                    );
                                    if !review.approved || review.confidence < params.min_conf {
                                        let _ = crate::git_ops::git_reset(&scope.work_path).await;
                                        result.patch = None;
                                        break;
                                    }
                                    confidence = confidence.min(review.confidence);
                                    if let Some(improved) = review
                                        .improved_patch
                                        .filter(|value| !value.trim().is_empty())
                                    {
                                        let _ = crate::git_ops::git_reset(&scope.work_path).await;
                                        let (improved_applied, _) = crate::git_ops::apply_patch(
                                            &scope.work_path,
                                            &improved,
                                        )
                                        .await;
                                        if !improved_applied {
                                            let _ =
                                                crate::git_ops::git_reset(&scope.work_path).await;
                                            result.patch = None;
                                            break;
                                        }
                                        reviewed_patch = improved;
                                    }
                                }
                                Err(error) => {
                                    artifact(
                                        &params.run_id,
                                        &attempt_id,
                                        "smith",
                                        "smith.retry_review_failed",
                                        "failed",
                                        &error.to_string(),
                                        json!({"agent": smith.name, "retry": retry + 1}),
                                    );
                                    let _ = crate::git_ops::git_reset(&scope.work_path).await;
                                    result.patch = None;
                                    break;
                                }
                            }
                        }
                        replaced = false;
                        smith_review.final_patch = reviewed_patch.clone();
                        result.explanation = retry_result.explanation;
                        result.files_changed = retry_result.files_changed;
                        result.patch = Some(reviewed_patch);
                        test =
                            crate::git_ops::run_tests(&scope.work_path, repository_trusted).await;
                        let _ = tx
                            .send(alog(
                                &agents.reaper,
                                &format!("Retry {}: {}", retry + 1, test_log_label(&test)),
                                if test.passed() { "success" } else { "warn" },
                            ))
                            .await;
                    }
                }
            }
            Err(e) => {
                let _ = tx
                    .send(alog(&agents.reaper, &format!("Retry error: {e}"), "warn"))
                    .await;
            }
        }
        let _ = tx.send(astatus(&agents.reaper.id, "idle", "")).await;
    }
    if replaced {
        // No retry was good enough. The patch before it was reviewed, so it is worth a draft.
        let _ = crate::git_ops::git_reset(&scope.work_path).await;
        let patch = &smith_review.final_patch;
        let (restored, _) = crate::git_ops::apply_patch(&scope.work_path, patch).await;
        if restored {
            let note = "No retry was better - going on with the patch that was reviewed";
            let _ = tx.send(alog(&agents.reaper, note, "warn")).await;
        }
    }

    artifact(
        &params.run_id,
        &attempt_id,
        "validate",
        "test.completed",
        test.status.as_str(),
        &test.output,
        json!({"runner": test.runner, "status": test.status.as_str()}),
    );

    if stopped(cost, Some(&smith_review.final_patch), confidence).await {
        return;
    }

    let final_diff = match crate::git_ops::stage_and_read_diff(&scope.work_path).await {
        Ok(diff) if !diff.trim().is_empty() => diff,
        Ok(_) => {
            let detail = compact_no_change_detail(&test);
            let _ = tx
                .send(alog(
                    &agents.gatekeeper,
                    "No commit-ready diff remained after validation - skipping PR",
                    "warn",
                ))
                .await;
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_held(&issue, &params.run_id, &attempt_id, "no_changes"),
            )
            .await;
            attempt_finisher
                .skipped_with_error(
                    "no_changes",
                    Some(&detail),
                    cost,
                    Some(&smith_review.final_patch),
                    confidence,
                )
                .await;
            return;
        }
        Err(e) => {
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_error(&issue, &params.run_id, &attempt_id),
            )
            .await;
            attempt_finisher
                .error(
                    &format!("Could not inspect final patch changes: {e}"),
                    cost,
                    confidence,
                )
                .await;
            return;
        }
    };
    smith_review.final_patch = final_diff.clone();

    let _ = tx
        .send(astatus(
            &agents.gatekeeper.id,
            "working",
            &format!("PR #{}", scope.issue_num),
        ))
        .await;

    let trust_gate_review =
        match crate::review::require_safe_review(&http, &scope.repo, &final_diff, "repo-reaper")
            .await
        {
            Ok(review) => review,
            Err(error) => {
                let reason = if error.is::<PublicationBlocked>() {
                    "trust_gate_blocked"
                } else {
                    "trust_gate_unavailable"
                };
                let detail = format!("TrustGate blocked publication: {error:#}");
                artifact(
                    &params.run_id,
                    &attempt_id,
                    "policy",
                    "trust_gate.blocked",
                    "blocked",
                    &detail,
                    json!({"repo": scope.repo}),
                );
                update_issue_status_comment(
                    &http,
                    &issue,
                    &scope,
                    &bot_token,
                    issue_comment_held(&issue, &params.run_id, &attempt_id, reason),
                )
                .await;
                attempt_finisher
                    .skipped_with_error(
                        reason,
                        Some(&detail),
                        cost,
                        Some(&smith_review.final_patch),
                        confidence,
                    )
                    .await;
                return;
            }
        };
    artifact(
        &params.run_id,
        &attempt_id,
        "policy",
        "trust_gate.safe",
        "succeeded",
        "TrustGate authorized the generated diff for publication.",
        json!({
            "review_id": trust_gate_review.id,
            "recommendation": trust_gate_review.recommendation,
            "risk_score": trust_gate_review.risk_score,
        }),
    );

    // The attempt took a while. If GitHub does not answer here, opening the pull request fails too.
    let path = format!("/repos/{}/issues/{}", scope.repo, scope.issue_num);
    let closed = gh_get(&http, &path, &[], Some(&bot_token))
        .await
        .is_ok_and(|now| now["state"] == "closed");
    if closed {
        let reason = "The issue was closed before the pull request could open.";
        let details = json!({"repo": scope.repo, "issue_number": scope.issue_num});
        let kind = "github.issue.closed";
        artifact(
            &params.run_id,
            &attempt_id,
            "policy",
            kind,
            "blocked",
            reason,
            details,
        );
        update_issue_status_comment(
            &http,
            &issue,
            &scope,
            &bot_token,
            issue_comment_held(&issue, &params.run_id, &attempt_id, ISSUE_CLOSED),
        )
        .await;
        attempt_finisher
            .skipped_with_error(
                ISSUE_CLOSED,
                Some(reason),
                cost,
                Some(&smith_review.final_patch),
                confidence,
            )
            .await;
        return;
    }

    // The last moment to stop: from here on a pull request may exist.
    if stopped(cost, Some(&smith_review.final_patch), confidence).await {
        return;
    }
    if let Err(reason) = place.still_free().await {
        artifact(
            &params.run_id,
            &attempt_id,
            "policy",
            "pr_limit.reached",
            "blocked",
            &reason,
            json!({"repo": scope.repo}),
        );
        update_issue_status_comment(
            &http,
            &issue,
            &scope,
            &bot_token,
            issue_comment_held(&issue, &params.run_id, &attempt_id, "pr_limit_reached"),
        )
        .await;
        attempt_finisher
            .skipped_with_error(
                "pr_limit_reached",
                Some(&reason),
                cost,
                Some(&smith_review.final_patch),
                confidence,
            )
            .await;
        return;
    }

    let budget = match request_pr_budget(
        http.clone(),
        &PrReservationRequest {
            product: "repo-reaper".into(),
            repository: scope.repo.clone(),
            run_id: params.run_id.clone(),
            action: "open_pull_request".into(),
            mandate_id: params.hivecore_mandate_id.clone(),
        },
    )
    .await
    {
        Ok(granted @ PrBudget::Granted(_)) => granted,
        Ok(PrBudget::Unconfigured) => PrBudget::Unconfigured,
        Ok(PrBudget::Denied(response)) => {
            artifact(
                &params.run_id,
                &attempt_id,
                "policy",
                "hivecore.pr_budget.denied",
                "blocked",
                &response.reason,
                json!({
                    "repo": scope.repo,
                    "limiting_layer": response.limiting_layer.as_str(),
                    "product_used": response.usage.product_used,
                    "product_limit": response.usage.product_limit,
                    "suite_used": response.usage.suite_used,
                    "suite_limit": response.usage.suite_limit,
                }),
            );
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_held(&issue, &params.run_id, &attempt_id, "pr_budget_denied"),
            )
            .await;
            attempt_finisher
                .skipped_with_error(
                    "pr_budget_denied",
                    Some(&response.reason),
                    cost,
                    Some(&smith_review.final_patch),
                    confidence,
                )
                .await;
            return;
        }
        Err(error) => {
            let detail = format!("HiveCore PR reservation failed: {error}");
            artifact(
                &params.run_id,
                &attempt_id,
                "policy",
                "hivecore.pr_budget.unavailable",
                "blocked",
                &detail,
                json!({"repo": scope.repo}),
            );
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_held(&issue, &params.run_id, &attempt_id, "pr_budget_unavailable"),
            )
            .await;
            attempt_finisher
                .skipped_with_error(
                    "pr_budget_unavailable",
                    Some(&detail),
                    cost,
                    Some(&smith_review.final_patch),
                    confidence,
                )
                .await;
            return;
        }
    };
    artifact(
        &params.run_id,
        &attempt_id,
        "submit",
        "github.pr.requested",
        "started",
        "Preparing commit, push, and pull request",
        json!({"repo": scope.repo, "issue_number": scope.issue_num}),
    );
    let validated = ValidatedChange::new(&test, test.status, confidence);
    let (pr, pr_number) = match publish_pull_request(
        &http,
        PullRequestPublishInput {
            run_id: &params.run_id,
            attempt_id: &attempt_id,
            issue: &issue,
            scope: &scope,
            agents: &agents,
            bot_token: &bot_token,
            bot_user: &bot_user,
            result: &result,
            smith_note: &smith_review.smith_note,
            change: &validated,
            reviewed_diff: &final_diff,
        },
        budget,
    )
    .await
    {
        Ok(outcome) => {
            artifact(
                &params.run_id,
                &attempt_id,
                "submit",
                "github.pr.opened",
                "succeeded",
                "Pull request opened",
                json!({
                    "pr_number": outcome.number,
                    "url": outcome.pr["html_url"],
                    "reservation_commit": outcome.reservation_commit,
                }),
            );
            (outcome.pr, outcome.number)
        }
        Err(e) => {
            // The reservation is settled inside publish_pull_request, and the
            // guard releases it even on a path that never reaches that code.
            artifact(
                &params.run_id,
                &attempt_id,
                "submit",
                "github.pr.failed",
                "failed",
                &e.to_string(),
                json!({"repo": scope.repo}),
            );
            // A stop can arrive this late too. While nobody knows whether the pull request
            // exists, the attempt must not say that it was cancelled.
            let known = e.downcast_ref::<crate::recovery::NobodyKnows>().is_none();
            if known && stopped(cost, Some(&smith_review.final_patch), confidence).await {
                return;
            }
            update_issue_status_comment(
                &http,
                &issue,
                &scope,
                &bot_token,
                issue_comment_error(&issue, &params.run_id, &attempt_id),
            )
            .await;
            attempt_finisher
                .error(&e.to_string(), cost, confidence)
                .await;
            return;
        }
    };

    let what = format!("open pull request {}#{pr_number}, ${cost:.4}", scope.repo);
    let _ = save(&what, || track_pr(pr_number, &scope.repo, &params.run_id)).await;
    drop(place); // From here on it counts as open.
    let duration = t_start.elapsed().as_secs_f64();
    let _ = save(&what, || {
        finish_attempt(IssueAttemptFinish {
            attempt_id: &attempt_id,
            status: IssueAttemptStatus::Fixed,
            pr_url: pr["html_url"].as_str(),
            pr_number: Some(pr_number),
            cost_usd: cost,
            patch_diff: Some(&smith_review.final_patch),
            error_msg: None,
            skip_reason: None,
            duration_seconds: Some(duration),
            confidence,
        })
    })
    .await;
    let _ = save(&what, || crate::recovery::settle(&attempt_id)).await;
    let _ = save("an agent's results", || {
        update_perf(
            &agents.reaper.name,
            &agents.reaper.provider,
            &agents.reaper.model,
            "reaper",
            "fixed",
            cost,
        )
    })
    .await;

    update_issue_status_comment(
        &http,
        &issue,
        &scope,
        &bot_token,
        issue_comment_fixed(
            &issue,
            &params.run_id,
            &attempt_id,
            pr_number,
            pr["html_url"].as_str().unwrap_or(""),
            &test,
        ),
    )
    .await;

    let _ = tx
        .send(alog(
            &agents.gatekeeper,
            &format!(
                "Kill confirmed — PR #{pr_number} → {}",
                pr["html_url"].as_str().unwrap_or("")
            ),
            "success",
        ))
        .await;
    let _ = tx
        .send(sse_ev(
            "issue_result",
            json!({
                "id": issue["id"],
                "status": "fixed",
                "pr": {
                    "number": pr_number,
                    "url": pr["html_url"],
                    "draft": validated.requires_draft(),
                    "repo": scope.repo,
                    "title": issue["title"],
                    "fix": result.explanation,
                    "diff": smith_review.final_patch,
                    "confidence": confidence,
                    "team": {
                        "judge": agents.judge.as_ref().map(|judge| judge.name.as_str()),
                        "reaper": agents.reaper.name.as_str(),
                        "smith": agents.smith.as_ref().map(|smith| smith.name.as_str()),
                        "gatekeeper": agents.gatekeeper.name.as_str(),
                    }
                }
            }),
        ))
        .await;
    let _ = tx.send(astatus(&agents.gatekeeper.id, "idle", "")).await;

    cleanup_work_path(&scope.work_path).await;
}
