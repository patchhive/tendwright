use axum::{
    extract::State,
    http::HeaderMap,
    response::sse::{Event, KeepAlive, Sse},
};
use patchhive_product_core::contract::{TargetSelectionMode, OPERATION_ID_HEADER};
use patchhive_product_core::scope_policy::{
    normalize_repo_name, RepoScopeDecision, RepoScopePolicy,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::convert::Infallible;
use std::sync::{
    atomic::{AtomicBool, AtomicI64, Ordering},
    Arc,
};
use tokio::sync::{mpsc, Semaphore};
use tokio::task::JoinSet;
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

use crate::active_run::{ActiveRun, ActiveRunGuard, STOPPED};
use crate::agents::{agent_dry_run_analysis, agent_score_issues, with_cost_budget, AiCostBudget};
use crate::db::{
    finish_run, get_lifetime_cost, record_run_artifact, save, save_dry_stalk_run, start_run,
    wait_for_conn, RunArtifactInput, RunStart, RunStatus,
};
use crate::ending::{self, hold, is_held, nothing_to_fix};
use crate::failed_issues::{hold_unchanged, text_version};
use crate::fix_worker::{
    alog, astatus, fix_one, sse, FixAgentPools, FixIssueJob, FixParams, FixRunContext,
};
use crate::github::{gh_get, search_repos};
use crate::recovery;
use crate::state::{AgentConfig, AppState};

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RunRequest {
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_min_stars")]
    pub min_stars: u32,
    #[serde(default = "default_max_repos")]
    pub max_repos: usize,
    #[serde(default = "default_max_issues")]
    pub max_issues: usize,
    #[serde(default = "default_min_fixability_score")]
    pub min_fixability_score: i64,
    #[serde(default = "default_labels")]
    pub labels: Vec<String>,
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    #[serde(default)]
    pub search_query: String,
    #[serde(default)]
    pub target_repo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_selection_mode: Option<TargetSelectionMode>,
    /// Work on this issue of `target_repo` and no other, whatever its labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_issue: Option<u64>,
    #[serde(default)]
    pub cost_budget_usd: f64,
    #[serde(default = "default_retry_count")]
    pub retry_count: usize,
    /// Set by HiveCore when this run originates from durable mandate work.
    /// The identifier is carried to the final PR authorization boundary; the
    /// owner limits themselves are always resolved by HiveCore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hivecore_mandate_id: Option<String>,
    /// Try issues again that just failed. Not part of a request: `run` sets it.
    #[serde(skip)]
    pub retry_failed: bool,
    /// The caller's own id for this run, from `OPERATION_ID_HEADER`.
    #[serde(skip)]
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunExecutionResult {
    pub run_id: String,
    pub total_attempted: usize,
    pub total_fixed: i64,
    pub cost_usd: f64,
    pub dry_run: bool,
    pub status: String,
}

/// Claim the single-operation lock and report the refusal on the stream.
///
/// The SSE response has already been returned with `200` by the time a run
/// task starts, so a claim failure that only returns `Err` closes the stream
/// with zero events and leaves the operator with no explanation. Every run
/// entry point must emit the refusal before giving up.
async fn claim_active_run(
    active: Arc<ActiveRun>,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
) -> Result<ActiveRunGuard, String> {
    match ActiveRunGuard::claim(active) {
        Ok(active) => Ok(active),
        Err(error) => {
            ending::refuse(tx, ending::BUSY, &error).await;
            Err(error)
        }
    }
}

fn default_language() -> String {
    "python".into()
}
fn default_min_stars() -> u32 {
    50
}
fn default_max_repos() -> usize {
    10
}
fn default_max_issues() -> usize {
    10
}
fn default_min_fixability_score() -> i64 {
    60
}
fn default_labels() -> Vec<String> {
    vec!["bug".into()]
}
fn default_concurrency() -> usize {
    3
}
fn default_retry_count() -> usize {
    3
}

fn cfg(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}

fn effective_cost_budget(requested: f64, configured_ceiling: f64) -> f64 {
    let requested = (requested.is_finite() && requested > 0.0).then_some(requested);
    let configured =
        (configured_ceiling.is_finite() && configured_ceiling > 0.0).then_some(configured_ceiling);
    match (requested, configured) {
        (Some(requested), Some(configured)) => requested.min(configured),
        (Some(requested), None) => requested,
        (None, Some(configured)) => configured,
        (None, None) => 0.0,
    }
}

pub(crate) fn persist_run_phase(run_id: &str, phase: &str, message: &str) {
    if let Err(error) = record_run_artifact(RunArtifactInput {
        run_id,
        attempt_id: None,
        phase,
        kind: "run.phase",
        status: "running",
        message,
        metadata: None,
    }) {
        tracing::warn!(run_id, phase, "could not persist run phase: {error:#}");
    }
}

fn normalized_target_repo(req: &RunRequest) -> Option<String> {
    normalize_repo_name(&req.target_repo)
}

const NO_AGENTS: &str = "No agents configured";

struct RunTeam {
    scout: AgentConfig,
    judges: Vec<AgentConfig>,
    reapers: Vec<AgentConfig>,
    smiths: Vec<AgentConfig>,
    gatekeepers: Vec<AgentConfig>,
}

struct FixWaveInput<'a> {
    state: &'a AppState,
    req: &'a RunRequest,
    tx: &'a mpsc::Sender<Result<Event, Infallible>>,
    pools: Arc<FixAgentPools>,
    fixable: &'a [Value],
    run_id: &'a str,
    run_cost: &'a Arc<AtomicI64>,
    ai_budget: Arc<AiCostBudget>,
    cancel_requested: &'a Arc<AtomicBool>,
    budget: f64,
    min_conf: i32,
}

/// Repository scope for a hunt, read from the suite-wide policy store.
///
/// A policy read failure produces a non-matching allowlist sentinel. This fails every
/// repository closed instead of silently treating unknown policy as unrestricted.
pub(crate) async fn load_filters() -> RepoScopePolicy {
    fn deny_all() -> RepoScopePolicy {
        RepoScopePolicy::new(
            ["patchhive-policy-load-failed/deny-all".to_string()]
                .into_iter()
                .collect(),
            Default::default(),
            Default::default(),
        )
    }

    let Ok(conn) = wait_for_conn().await else {
        tracing::error!("repo-reaper: could not open the database to read repository scope");
        return deny_all();
    };
    match patchhive_product_core::repo_policy::scope_policy(&conn) {
        Ok(policy) => policy,
        Err(error) => {
            tracing::error!("repo-reaper: could not read repository scope: {error}");
            deny_all()
        }
    }
}

/// What a run was started with, for people who look at it later. Nothing that they change in
/// the meantime has an effect on it.
pub fn run_settings(config_json: &str) -> Value {
    serde_json::from_str(config_json).unwrap_or(Value::Null)
}

/// Nothing can be saved about a run without its start, so it must not go on then.
async fn begin_run(
    active: &ActiveRunGuard,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    run: RunStart<'_>,
) -> Result<(), String> {
    let what = format!("run {}, so it did not start", run.run_id);
    let started = json!({ "run_id": run.run_id, "settings": run_settings(run.config_json) });
    let (run_id, dry_run) = (run.run_id, run.dry_run);
    let Err(error) = save(&what, || start_run(run)).await else {
        active.started(run_id, dry_run);
        // A reader that loses the stream can look the run up.
        let _ = tx.send(sse("run_started", started)).await;
        return Ok(());
    };
    let reason = format!("Could not save {what}: {error:#}");
    ending::refuse(tx, ending::REFUSED, &reason).await;
    Err(reason)
}

fn select_run_team(
    agents_snap: &std::collections::HashMap<String, AgentConfig>,
) -> Option<RunTeam> {
    if agents_snap.is_empty() {
        return None;
    }

    let scouts: Vec<_> = agents_snap
        .values()
        .filter(|a| a.role == "scout")
        .cloned()
        .collect();
    let fallback: Vec<_> = if scouts.is_empty() {
        agents_snap.values().take(1).cloned().collect()
    } else {
        scouts
    };
    let scout = fallback.first()?.clone();
    let reapers: Vec<_> = agents_snap
        .values()
        .filter(|a| a.role == "reaper")
        .cloned()
        .collect();
    let reaper_list = if reapers.is_empty() {
        fallback.clone()
    } else {
        reapers
    };
    let gatekeepers: Vec<_> = agents_snap
        .values()
        .filter(|a| a.role == "gatekeeper")
        .cloned()
        .collect();

    Some(RunTeam {
        scout,
        judges: agents_snap
            .values()
            .filter(|a| a.role == "judge")
            .cloned()
            .collect(),
        reapers: reaper_list.clone(),
        smiths: agents_snap
            .values()
            .filter(|a| a.role == "smith")
            .cloned()
            .collect(),
        gatekeepers: if gatekeepers.is_empty() {
            reaper_list
        } else {
            gatekeepers
        },
    })
}

async fn score_discovered_issues(
    http: &reqwest::Client,
    issues: &mut [Value],
    scout: &AgentConfig,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
) -> bool {
    if issues.is_empty() {
        return true;
    }

    match agent_score_issues(http, issues, scout).await {
        Ok(_) => true,
        Err(e) => {
            let _ = tx
                .send(alog(scout, &format!("Scoring failed: {e}"), "warn"))
                .await;
            false
        }
    }
}

/// Where a run looks for issues, and for whom.
#[derive(Clone, Copy)]
struct Search<'a> {
    http: &'a reqwest::Client,
    req: &'a RunRequest,
    scout: &'a AgentConfig,
    filters: &'a RepoScopePolicy,
    tx: &'a mpsc::Sender<Result<Event, Infallible>>,
    /// Once it is true, the search ends with what it has.
    cancel: &'a AtomicBool,
}

/// What a run looked at.
struct Targets {
    repos: Vec<Value>,
    issues: Vec<Value>,
    scoring_available: bool,
}

/// Err when GitHub could not be asked, or the request names no usable target.
async fn collect_targets(search: Search<'_>, hunt: Option<&str>) -> Result<Targets, NotFound> {
    let Search {
        http,
        req,
        scout,
        tx,
        ..
    } = search;
    let (repos, found) = match discover(search).await {
        Ok(found) => found,
        Err(problem) => {
            let _ = tx.send(alog(scout, &problem.reason, "warn")).await;
            return Err(problem);
        }
    };
    let (mut held, mut issues): (Vec<_>, Vec<_>) = found.into_iter().partition(is_held);

    let stopped = || search.cancel.load(Ordering::SeqCst);
    // Before scoring, which costs money too.
    if let Some(run_id) = hunt.filter(|_| !stopped()) {
        held.extend(crate::pr_limit::hold_full(http, &mut issues, run_id).await);
        if !req.retry_failed {
            held.extend(hold_unchanged(http, &mut issues, run_id).await);
        }
    }
    let scoring_available = if stopped() {
        for issue in &mut issues {
            hold(
                issue,
                "The run was stopped before the Scout scored this.",
                true,
            );
        }
        true
    } else {
        score_discovered_issues(http, &mut issues, scout, tx).await
    };
    issues.extend(held);
    Ok(Targets {
        repos,
        issues,
        scoring_available,
    })
}

/// Discovery that did not work, which is not the same as finding nothing.
struct NotFound {
    reason: String,
    /// It may work later.
    retry: bool,
}

impl NotFound {
    fn for_good(reason: impl Into<String>) -> Self {
        let reason = reason.into();
        Self {
            reason,
            retry: false,
        }
    }

    fn for_now(reason: String) -> Self {
        Self {
            reason,
            retry: true,
        }
    }
}

pub(crate) fn classify_write_eligibility(
    issues: &mut [Value],
    scoring_available: bool,
    min_fixability_score: i64,
    max_issues: usize,
) -> Vec<Value> {
    let threshold = min_fixability_score.clamp(0, 100);
    for issue in issues.iter_mut().filter(|issue| !is_held(issue)) {
        let score = issue["fixability_score"].as_i64().unwrap_or(0);
        if !scoring_available {
            let reason =
                "Scout scoring was unavailable, so write eligibility could not be established.";
            hold(issue, reason, true);
        } else if score < threshold {
            let reason = format!("Below the {threshold}/100 write eligibility threshold.");
            hold(issue, &reason, false);
        } else {
            issue["status"] = json!("eligible");
            issue["eligibility_reason"] = json!(format!(
                "Meets the {threshold}/100 write eligibility threshold."
            ));
        }
    }

    issues
        .iter()
        .filter(|issue| issue["status"] == "eligible")
        .take(max_issues)
        .cloned()
        .collect()
}

async fn emit_queued_targets(
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    scout: &AgentConfig,
    repos: &[Value],
    all_issues: &[Value],
    fixable: &[Value],
) {
    let _ = tx.send(sse("issues", json!({"issues": all_issues}))).await;
    let _ = tx
        .send(alog(
            scout,
            &format!("{} repos, {} bugs found", repos.len(), all_issues.len()),
            "success",
        ))
        .await;
    let _ = tx
        .send(alog(
            scout,
            &format!("Queued {}/{} for reaping", fixable.len(), all_issues.len()),
            "success",
        ))
        .await;
}

/// `stopped` is how many issues the run was going to work on, if a person stopped it.
async fn finalize_run_with_summary(
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    run_id: &str,
    run_cost: &Arc<AtomicI64>,
    attempted: usize,
    stopped: Option<usize>,
) -> RunExecutionResult {
    let (total_fixed, failed_attempts, settled): (i64, i64, usize) = {
        wait_for_conn()
            .await
            .inspect_err(|error| tracing::error!(run_id, "could not count the attempts: {error:#}"))
            .ok()
            .and_then(|conn| conn
            .query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN status='fixed' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status IN ('error', 'failed', 'rejected', 'skipped') THEN 1 ELSE 0 END), 0),
                COUNT(CASE WHEN COALESCE(skip_reason, '')<>'cancelled' THEN 1 END)
             FROM repo_reaper_issue_attempts WHERE run_id=?",
            [run_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            ).ok())
            .unwrap_or((0, 0, 0))
    };

    let rc = run_cost.load(Ordering::Relaxed) as f64 / 1_000_000.0;
    let unfixed = ending::unfixed(run_id).await.unwrap_or_else(|error| {
        tracing::error!(run_id, "could not read why attempts failed: {error:#}");
        ending::Unfixed {
            reason: format!("RepoReaper could not read why: {error:#}"),
            refused: false,
        }
    });
    // A stop that came after the last issue changed nothing.
    let cut_short = stopped.is_some_and(|planned| settled < planned);
    let run_status = if cut_short {
        RunStatus::Cancelled
    } else if attempted == 0 || (total_fixed == 0 && unfixed.refused) {
        RunStatus::Skipped
    } else if total_fixed == attempted as i64 {
        RunStatus::Done
    } else if total_fixed > 0 {
        RunStatus::Partial
    } else {
        RunStatus::Failed
    };
    let _ = save(&format!("the result of run {run_id}, ${rc:.4}"), || {
        finish_run(run_id, total_fixed, attempted as i64, rc, run_status)
    })
    .await;
    // One of the pull requests may exist without us knowing.
    let uncertain = recovery::is_uncertain(run_id).unwrap_or(true);
    let status = if uncertain {
        recovery::UNCERTAIN
    } else {
        run_status.as_str()
    };
    let log_type = match run_status {
        RunStatus::Done => "success",
        RunStatus::NoCandidates => "warn",
        RunStatus::Partial => "warn",
        RunStatus::Failed => "error",
        RunStatus::Skipped | RunStatus::Cancelled => "warn",
    };
    let summary = match run_status {
        RunStatus::Done => format!("Hunt complete — {total_fixed}/{attempted} kills | ${rc:.4}"),
        RunStatus::NoCandidates => {
            format!("Hunt complete — no matching candidates found | ${rc:.4}")
        }
        RunStatus::Partial => format!("Hunt partial — {total_fixed}/{attempted} kills, {failed_attempts} failed or held | ${rc:.4}"),
        RunStatus::Failed => format!("Hunt failed — {total_fixed}/{attempted} kills, {failed_attempts} failed or held | ${rc:.4}"),
        RunStatus::Skipped => format!("Hunt skipped by a safety gate | ${rc:.4}"),
        RunStatus::Cancelled => {
            format!("Hunt stopped by a person — {total_fixed}/{attempted} kills | ${rc:.4}")
        }
    };
    let reason = if cut_short {
        STOPPED
    } else if attempted == 0 {
        "The AI budget was spent before a patch could be tried."
    } else {
        &unfixed.reason
    };
    let _ = tx.send(sse("phase", json!({"phase": status}))).await;
    let _ = tx
        .send(sse("log", json!({"msg": summary, "type": log_type})))
        .await;
    let end = json!({
        "failed_attempts": failed_attempts,
        "status": status,
        "reason": reason,
        "total_fixed": total_fixed,
        "total_attempted": attempted,
        "run_id": run_id,
        "cost": rc
    });
    ending::end(tx, run_id, end).await;
    RunExecutionResult {
        run_id: run_id.to_string(),
        total_attempted: attempted,
        total_fixed,
        cost_usd: rc,
        dry_run: false,
        status: status.to_string(),
    }
}

async fn run_fix_wave(input: FixWaveInput<'_>) -> usize {
    let FixWaveInput {
        state,
        req,
        tx,
        pools,
        fixable,
        run_id,
        run_cost,
        ai_budget,
        cancel_requested,
        budget,
        min_conf,
    } = input;
    let sem = Arc::new(Semaphore::new(req.concurrency));
    let context = FixRunContext {
        agents: pools,
        sem,
        process_sem: state.process_worker_semaphore.clone(),
        params: FixParams {
            retry_count: req.retry_count,
            min_conf,
            run_id: run_id.to_string(),
            cancel_requested: cancel_requested.clone(),
            hivecore_mandate_id: req.hivecore_mandate_id.clone(),
        },
        tx: tx.clone(),
        http: state.http.clone(),
    };

    let total = fixable.len();
    let mut scheduled = 0;
    let mut next = 0;
    let mut workers = JoinSet::new();
    loop {
        while next < total
            && workers.len() < req.concurrency
            && !cancel_requested.load(Ordering::SeqCst)
            && !ai_budget.is_exhausted()
        {
            let job = FixIssueJob {
                issue: fixable[next].clone(),
                idx: next,
                context: context.clone(),
            };
            let task_budget = ai_budget.clone();
            workers.spawn(async move {
                with_cost_budget(task_budget, fix_one(job)).await;
            });
            next += 1;
            scheduled += 1;
        }
        if workers.is_empty() {
            break;
        }
        if let Some(Err(error)) = workers.join_next().await {
            tracing::warn!("RepoReaper fix worker failed to join: {error}");
        }
        let rc = tell_cost(tx, run_cost).await;
        if (ai_budget.is_exhausted() || (budget > 0.0 && rc >= budget))
            && !cancel_requested.load(Ordering::SeqCst)
        {
            cancel_requested.store(true, Ordering::SeqCst);
            let _ = tx.send(sse("log", json!({"msg":format!("Budget ${budget:.2} reached or cannot admit another model call — finishing in-flight work and cancelling new hunts"),"type":"warn"}))).await;
        }
    }
    scheduled
}

/// Tell the page what the run has cost so far, in USD.
async fn tell_cost(tx: &mpsc::Sender<Result<Event, Infallible>>, run_cost: &AtomicI64) -> f64 {
    let cost = run_cost.load(Ordering::Relaxed) as f64 / 1_000_000.0;
    let costs = json!({ "run_cost": cost, "lifetime_cost": get_lifetime_cost().ok() });
    let _ = tx.send(sse("cost_update", costs)).await;
    cost
}

/// An issue as the rest of the run knows it.
fn candidate(issue: &Value, repo: &str, repo_url: &Value) -> Value {
    json!({
        "id": issue["id"], "number": issue["number"], "title": issue["title"],
        "body": issue["body"].as_str().unwrap_or("").chars().take(500).collect::<String>(),
        "labels": issue["labels"].as_array().into_iter().flatten().filter_map(|label| label["name"].as_str()).collect::<Vec<_>>(),
        "comments": issue["comments"], "created": issue["created_at"],
        "url": issue["html_url"], "repo": repo, "repo_url": repo_url,
        "text_version": text_version(issue),
        "status": "queued", "fixability_score": null, "fixability_reason": "",
    })
}

/// The one issue that was asked for, held if there is nothing left to do on it.
async fn named_issue(
    http: &reqwest::Client,
    repo: &str,
    repo_url: &Value,
    number: u64,
) -> Result<Value, NotFound> {
    let path = format!("/repos/{repo}/issues/{number}");
    let issue = match gh_get(http, &path, &[], None).await {
        Ok(issue) => issue,
        Err(error) => {
            let reason = format!("Issue {repo}#{number} could not be read: {error}");
            if !["-> 404", "-> 410"]
                .iter()
                .any(|gone| reason.contains(gone))
            {
                return Err(NotFound::for_now(reason));
            }
            let mut gone = json!({ "repo": repo, "number": number, "stale": true });
            hold(&mut gone, &format!("Issue {repo}#{number} is gone."), false);
            return Ok(gone);
        }
    };
    let mut found = candidate(&issue, repo, repo_url);
    if issue["pull_request"].is_object() {
        let reason = format!("{repo}#{number} is a pull request, not an issue.");
        hold(&mut found, &reason, false);
    } else if issue["state"] == "closed" {
        hold(
            &mut found,
            &format!("Issue {repo}#{number} is closed."),
            false,
        );
        found["stale"] = json!(true);
    }
    Ok(found)
}

async fn discover(search: Search<'_>) -> Result<(Vec<Value>, Vec<Value>), NotFound> {
    let Search {
        http,
        req,
        filters,
        tx,
        ..
    } = search;
    if req.target_issue.is_some()
        && (req.target_selection_mode == Some(TargetSelectionMode::Discovery)
            || req.target_repo.trim().is_empty())
    {
        return Err(NotFound::for_good(
            "A target issue needs a target repo; nothing was started",
        ));
    }

    if req.target_selection_mode == Some(TargetSelectionMode::Direct)
        && req.target_repo.trim().is_empty()
    {
        return Err(NotFound::for_good(
            "Target repo mode requires an owner/repo target; autonomous discovery was not started",
        ));
    }

    if req.target_selection_mode == Some(TargetSelectionMode::Discovery) {
        return discover_repositories(search).await;
    }

    if let Some(target_repo) = normalized_target_repo(req) {
        return discover_target_repo(http, req, &target_repo, filters, tx).await;
    }

    if !req.target_repo.trim().is_empty() {
        return Err(NotFound::for_good(
            "Target repo must use owner/repo format; no autonomous hunt was started",
        ));
    }

    discover_repositories(search).await
}

async fn discover_repositories(search: Search<'_>) -> Result<(Vec<Value>, Vec<Value>), NotFound> {
    let Search {
        http,
        req,
        scout,
        filters,
        tx,
        cancel,
    } = search;
    let query = discovery_query(req);
    let search_limit = discovery_repository_search_limit(req.max_repos);
    let discovered = match search_repos(http, &query, search_limit).await {
        Ok(repos) => repos,
        Err(error) => {
            return Err(NotFound::for_now(format!(
                "GitHub repository discovery failed for `{query}`: {error}"
            )));
        }
    };
    let search_result_count = discovered.len();

    let mut repos = Vec::new();
    let mut all_issues = Vec::new();
    let mut inspected = 0usize;
    for repo in discovered {
        if repos.len() >= req.max_repos
            || all_issues.len() >= req.max_issues
            || cancel.load(Ordering::SeqCst)
        {
            break;
        }
        let full_name = repo["full_name"].as_str().unwrap_or("");
        if full_name.is_empty()
            || !filters.allows(full_name)
            || repo["open_issues_count"].as_u64().unwrap_or(0) == 0
        {
            continue;
        }
        inspected += 1;
        let labels = req.labels.join(",");
        let remaining = req
            .max_issues
            .saturating_sub(all_issues.len())
            .clamp(1, 100);
        let per_page = remaining.to_string();
        match gh_get(
            http,
            &format!("/repos/{full_name}/issues"),
            &[
                ("state", "open"),
                ("labels", &labels),
                ("per_page", &per_page),
            ],
            None,
        )
        .await
        {
            Ok(items) => {
                let before = all_issues.len();
                for iss in items.as_array().into_iter().flatten() {
                    if iss["pull_request"].is_object() {
                        continue;
                    }
                    all_issues.push(candidate(iss, full_name, &repo["html_url"]));
                }
                if all_issues.len() > before {
                    repos.push(repo);
                }
            }
            Err(e) => {
                let _ = tx
                    .send(alog(scout, &format!("Skipped {full_name}: {e}"), "warn"))
                    .await;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }

    let labels = if req.labels.is_empty() {
        "any label".to_string()
    } else {
        req.labels.join(", ")
    };
    let inspected_noun = repository_noun(inspected);
    let matched_noun = repository_noun(repos.len());
    let message = if all_issues.is_empty() {
        format!(
            "Autonomous discovery inspected {inspected} eligible {inspected_noun} from {search_result_count} repository search results but found no open issues matching: {labels}. Try a broader discovery query, different labels, or a larger repository cap."
        )
    } else {
        format!(
            "Autonomous discovery inspected {inspected} eligible {inspected_noun} and found {} matching issues across {} {matched_noun}.",
            all_issues.len(),
            repos.len()
        )
    };
    let _ = tx
        .send(alog(
            scout,
            &message,
            if all_issues.is_empty() {
                "warn"
            } else {
                "success"
            },
        ))
        .await;
    let _ = tx
        .send(sse(
            "repos",
            json!({"repos": repos.iter().map(|r| json!({
                "id": r["id"], "full_name": r["full_name"], "description": r["description"],
                "stars": r["stargazers_count"], "language": r["language"],
                "url": r["html_url"], "open_issues": r["open_issues_count"],
            })).collect::<Vec<_>>()}),
        ))
        .await;
    Ok((repos, all_issues))
}

fn discovery_query(req: &RunRequest) -> String {
    if !req.search_query.trim().is_empty() {
        return req.search_query.trim().to_string();
    }

    let mut qualifiers = vec![
        format!("stars:>{}", req.min_stars),
        "is:public".to_string(),
        "archived:false".to_string(),
    ];
    if !req.language.trim().is_empty() {
        qualifiers.push(format!("language:{}", req.language.trim()));
    }
    qualifiers.join(" ")
}

fn discovery_repository_search_limit(repository_cap: usize) -> usize {
    repository_cap.saturating_mul(10).clamp(25, 100)
}

fn repository_noun(count: usize) -> &'static str {
    if count == 1 {
        "repository"
    } else {
        "repositories"
    }
}

async fn discover_target_repo(
    http: &reqwest::Client,
    req: &RunRequest,
    target_repo: &str,
    filters: &RepoScopePolicy,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
) -> Result<(Vec<Value>, Vec<Value>), NotFound> {
    match filters.decision(target_repo) {
        RepoScopeDecision::Allowed => {}
        decision => {
            return Err(NotFound::for_good(decision.message(target_repo)));
        }
    }

    let repo = match gh_get(http, &format!("/repos/{target_repo}"), &[], None).await {
        Ok(repo) => repo,
        Err(e) => {
            return Err(NotFound::for_now(format!(
                "Target repo {target_repo} could not be read: {e}"
            )));
        }
    };
    let repos = vec![repo.clone()];

    let _ = tx
        .send(sse(
            "repos",
            json!({"repos": [{
                "id": repo["id"],
                "full_name": repo["full_name"],
                "description": repo["description"],
                "stars": repo["stargazers_count"],
                "language": repo["language"],
                "url": repo["html_url"],
                "open_issues": repo["open_issues_count"],
            }]}),
        ))
        .await;

    if let Some(number) = req.target_issue {
        let issue = named_issue(http, target_repo, &repo["html_url"], number).await?;
        return Ok((repos, vec![issue]));
    }

    let labels = req.labels.join(",");
    let per_page = req.max_issues.clamp(5, 100).to_string();
    let mut all_issues = Vec::new();
    match gh_get(
        http,
        &format!("/repos/{target_repo}/issues"),
        &[
            ("state", "open"),
            ("labels", &labels),
            ("per_page", &per_page),
        ],
        None,
    )
    .await
    {
        Ok(items) => {
            for iss in items.as_array().into_iter().flatten() {
                if iss["pull_request"].is_object() {
                    continue;
                }
                all_issues.push(candidate(iss, target_repo, &repo["html_url"]));
            }
        }
        Err(e) => {
            return Err(NotFound::for_now(format!(
                "The issues of {target_repo} could not be read: {e}"
            )));
        }
    }

    Ok((repos, all_issues))
}

/// The id that a caller gave the run, so that it can ask about it later.
fn operation_id(headers: &HeaderMap) -> Option<String> {
    let id = headers.get(OPERATION_ID_HEADER)?.to_str().ok()?.trim();
    (!id.is_empty() && id.len() <= 100).then(|| id.to_string())
}

pub async fn dry_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::Json(mut req): axum::Json<RunRequest>,
) -> Sse<impl futures::Stream<Item = Result<Event, Infallible>>> {
    req.operation_id = operation_id(&headers);
    let (tx, rx) = mpsc::channel(128);
    tokio::spawn(execute_dry_run(state, req, tx));

    Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default())
}

pub async fn execute_dry_run(
    state: AppState,
    req: RunRequest,
    tx: mpsc::Sender<Result<Event, Infallible>>,
) -> Result<RunExecutionResult, String> {
    let mut req = normalized_run_request(req);
    let active = claim_active_run(state.active_run.clone(), &tx).await?;
    let tx = active.keep(tx);
    let _working = patchhive_product_core::activity::begin("repo-reaper", None);
    let agents_snap = state.agents.read().await.clone();
    let Some(team) = select_run_team(&agents_snap) else {
        ending::refuse(&tx, ending::REFUSED, NO_AGENTS).await;
        return Err(NO_AGENTS.into());
    };
    let filters = load_filters().await;
    let run_id = Uuid::new_v4().to_string()[..12].to_string();
    let run_cost = Arc::new(AtomicI64::new(0));
    // What is saved about the run has the budget that holds.
    req.cost_budget_usd = effective_cost_budget(
        req.cost_budget_usd,
        cfg("COST_BUDGET_USD").parse().unwrap_or(0.0),
    );
    let ai_budget = AiCostBudget::new(req.cost_budget_usd, run_cost.clone());
    let run_config_json = serde_json::to_string(&req).unwrap_or_else(|_| "{}".to_string());
    begin_run(
        &active,
        &tx,
        RunStart {
            run_id: &run_id,
            config_json: &run_config_json,
            operation_id: req.operation_id.as_deref(),
            dry_run: true,
        },
    )
    .await?;

    let _ = tx.send(sse("phase", json!({"phase":"scan"}))).await;
    persist_run_phase(
        &run_id,
        "discover",
        "Dry Stalk repository discovery started",
    );
    let _ = tx
        .send(alog(
            &team.scout,
            "[DRY STALK] Scanning — no reaping will happen",
            "info",
        ))
        .await;

    let search = Search {
        http: &state.http,
        req: &req,
        scout: &team.scout,
        filters: &filters,
        tx: &tx,
        cancel: &active.cancel,
    };
    let targets = with_cost_budget(ai_budget.clone(), collect_targets(search, None)).await;
    let Targets {
        repos,
        mut issues,
        scoring_available,
    } = match targets {
        Ok(targets) => targets,
        Err(problem) => return Ok(end_without_issues(&tx, &run_id, &problem, true).await),
    };
    let scored = issues
        .iter()
        .filter(|issue| !is_held(issue))
        .take(req.max_issues)
        .cloned()
        .collect::<Vec<_>>();
    let eligible = classify_write_eligibility(
        &mut issues,
        scoring_available,
        req.min_fixability_score,
        req.max_issues,
    );
    let scoring_evidence = if active.stopped_by_person() {
        format!("Stopped with {} issues found", issues.len())
    } else if scored.is_empty() {
        "Discovery produced no candidate issues to score".to_string()
    } else if scoring_available {
        format!(
            "PatchHive Scout scored {} candidate issues; {} met the configured write threshold",
            scored.len(),
            eligible.len()
        )
    } else {
        format!(
            "Scout scoring was unavailable for {} candidate issues; all candidates were held",
            scored.len()
        )
    };
    persist_run_phase(&run_id, "scoring", &scoring_evidence);
    let _ = tx
        .send(sse("issues", json!({"issues": issues.clone()})))
        .await;
    let no_candidates = scored.is_empty();
    let mut analysis_available = false;
    let mut report = None;
    // From here on a stop comes too late to change anything.
    let stopped = active.stopped_by_person();
    if stopped {
        let note = "[DRY STALK] Stopped before the Scout report — what was found so far is saved";
        let _ = tx.send(alog(&team.scout, note, "warn")).await;
    } else if no_candidates {
        let _ = tx
            .send(alog(
                &team.scout,
                "[DRY STALK] Discovery completed with no matching issues — Scout analysis was skipped and no changes were made",
                "warn",
            ))
            .await;
    } else if scoring_available {
        let _ = tx
            .send(alog(
                &team.scout,
                &format!(
                    "[DRY STALK] Found {} scored issues; {} meet the write threshold — 0 changes made",
                    scored.len(),
                    eligible.len()
                ),
                "success",
            ))
            .await;

        // The same issues, which now also say whether a mission may work on them.
        let judged = issues
            .iter()
            .filter(|issue| scored.iter().any(|one| one["id"] == issue["id"]))
            .cloned()
            .collect::<Vec<_>>();
        let analysis = agent_dry_run_analysis(&state.http, &judged, &repos, &team.scout);
        let (analysis_result, _) = with_cost_budget(ai_budget, analysis).await;
        match analysis_result {
            Ok(next_report) => {
                let next_report = serde_json::to_value(next_report).unwrap_or_else(|error| {
                        json!({"error": format!("could not encode typed dry-run report: {error}")})
                    });
                report = Some(next_report.clone());
                analysis_available = true;
                persist_run_phase(&run_id, "analysis", "Scout assessment completed");
                let _ = tx
                    .send(sse("dry_run_report", json!({"report": next_report})))
                    .await;
            }
            Err(e) => {
                let _ = tx
                    .send(alog(
                        &team.scout,
                        &format!("Dry-run analysis failed: {e}"),
                        "warn",
                    ))
                    .await;
            }
        }
    } else {
        let _ = tx
                .send(alog(
                    &team.scout,
                    &format!(
                        "[DRY STALK] Found {} candidates, but Scout scoring and analysis could not run — 0 changes made",
                        scored.len()
                    ),
                    "warn",
                ))
                .await;
    }
    let rc = run_cost.load(Ordering::Relaxed) as f64 / 1_000_000.0;
    let _ = save(&format!("the report of dry run {run_id}"), || {
        save_dry_stalk_run(
            &run_id,
            &repos,
            &issues,
            report.as_ref(),
            scoring_available,
            analysis_available,
        )
    })
    .await;
    let (nothing, reason, retry) = nothing_to_fix(&issues);
    let completed_status = if stopped {
        RunStatus::Cancelled
    } else if issues.is_empty() {
        RunStatus::NoCandidates
    } else if no_candidates {
        RunStatus::Skipped
    } else if scoring_available && analysis_available {
        RunStatus::Done
    } else {
        RunStatus::Partial
    };
    let completed_status_label = if no_candidates && !stopped {
        nothing
    } else {
        completed_status.as_str()
    };
    let _ = save(&format!("the result of run {run_id}, ${rc:.4}"), || {
        finish_run(&run_id, 0, scored.len() as i64, rc, completed_status)
    })
    .await;

    let end = json!({
        "analysis_available": analysis_available,
        "dry_run": true,
        "scoring_available": scoring_available,
        "total_fixed": 0,
        "total_attempted": scored.len(),
        "total_would_reap": eligible.len(),
        "run_id": run_id,
        "cost": rc,
        "status": completed_status_label,
        "reason": if stopped { STOPPED } else if no_candidates { reason.as_str() } else { "" },
        "retry": no_candidates && retry && !stopped
    });
    ending::end(&tx, &run_id, end).await;
    Ok(RunExecutionResult {
        run_id,
        total_attempted: scored.len(),
        total_fixed: 0,
        cost_usd: rc,
        dry_run: true,
        status: completed_status_label.into(),
    })
}

pub async fn run(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::Json(mut req): axum::Json<RunRequest>,
) -> Sse<impl futures::Stream<Item = Result<Event, Infallible>>> {
    // An operator, or HiveCore with an approval, aimed this run at one repository.
    req.retry_failed = req.target_selection_mode != Some(TargetSelectionMode::Discovery)
        && normalized_target_repo(&req).is_some();
    req.operation_id = operation_id(&headers);
    let (tx, rx) = mpsc::channel(256);
    tokio::spawn(execute_run(state, req, tx.clone()));

    Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default())
}

pub async fn execute_run(
    state: AppState,
    req: RunRequest,
    tx: mpsc::Sender<Result<Event, Infallible>>,
) -> Result<RunExecutionResult, String> {
    let mut req = normalized_run_request(req);
    let http = state.http.clone();
    let agents_arc = state.agents.clone();
    let active = claim_active_run(state.active_run.clone(), &tx).await?;
    let tx = active.keep(tx);
    let _working = patchhive_product_core::activity::begin("repo-reaper", None);
    if let Some(reason) = crate::db::opt_out_list_refusal().await {
        ending::refuse(&tx, ending::REFUSED, &reason).await;
        return Err(reason);
    }

    let run_id = Uuid::new_v4().to_string()[..12].to_string();
    let run_cost = Arc::new(AtomicI64::new(0));
    let budget = effective_cost_budget(
        req.cost_budget_usd,
        cfg("COST_BUDGET_USD").parse().unwrap_or(0.0),
    );
    // What is saved about the run has the budget that holds.
    req.cost_budget_usd = budget;
    let ai_budget = AiCostBudget::new(budget, run_cost.clone());
    let min_conf = cfg("MIN_REVIEW_CONFIDENCE").parse().unwrap_or(40i32);

    let agents_snap = agents_arc.read().await.clone();
    let Some(team) = select_run_team(&agents_snap) else {
        ending::refuse(&tx, ending::REFUSED, NO_AGENTS).await;
        return Err(NO_AGENTS.into());
    };
    let pools = Arc::new(FixAgentPools {
        judges: team.judges.clone(),
        reapers: team.reapers.clone(),
        smiths: team.smiths.clone(),
        gatekeepers: team.gatekeepers.clone(),
    });
    if let Some(reason) = crate::readiness::hunt_refusal(&http, &pools).await {
        ending::refuse(&tx, ending::REFUSED, &reason).await;
        return Err(reason);
    }

    let filters = load_filters().await;
    let run_config_json = serde_json::to_string(&req).unwrap_or_else(|_| "{}".to_string());
    begin_run(
        &active,
        &tx,
        RunStart {
            run_id: &run_id,
            config_json: &run_config_json,
            operation_id: req.operation_id.as_deref(),
            dry_run: false,
        },
    )
    .await?;
    if budget <= 0.0 {
        let _ = tx.send(sse("log", json!({"msg":"No cost budget configured — run is currently uncapped","type":"warn"}))).await;
    }

    let _ = tx.send(sse("phase", json!({"phase":"scan"}))).await;
    persist_run_phase(
        &run_id,
        "discover",
        "Repository and issue discovery started",
    );
    let _ = tx.send(astatus(&team.scout.id, "working", "Hunting")).await;

    let targets = with_cost_budget(
        ai_budget.clone(),
        collect_targets(
            Search {
                http: &http,
                req: &req,
                scout: &team.scout,
                filters: &filters,
                tx: &tx,
                cancel: &active.cancel,
            },
            Some(&run_id),
        ),
    )
    .await;
    let Targets {
        repos,
        issues: mut all_issues,
        scoring_available,
    } = match targets {
        Ok(targets) => targets,
        Err(problem) => return Ok(end_without_issues(&tx, &run_id, &problem, false).await),
    };
    let fixable = classify_write_eligibility(
        &mut all_issues,
        scoring_available,
        req.min_fixability_score,
        req.max_issues,
    );

    let _ = tx.send(sse("phase", json!({"phase":"triage"}))).await;
    persist_run_phase(&run_id, "triage", "Candidate issue triage started");
    let _ = tx
        .send(astatus(&team.scout.id, "working", "Judging issues"))
        .await;
    emit_queued_targets(&tx, &team.scout, &repos, &all_issues, &fixable).await;
    let _ = tx.send(astatus(&team.scout.id, "idle", "")).await;

    // Stopped before the first attempt, or nothing to attempt.
    let stopped = active.stopped_by_person();
    if stopped || fixable.is_empty() {
        let rc = run_cost.load(Ordering::Relaxed) as f64 / 1_000_000.0;
        let (status, reason, retry) = if stopped {
            (RunStatus::Cancelled.as_str(), STOPPED.to_string(), false)
        } else {
            nothing_to_fix(&all_issues)
        };
        let saved = if stopped {
            RunStatus::Cancelled
        } else if all_issues.is_empty() {
            RunStatus::NoCandidates
        } else {
            RunStatus::Skipped
        };
        persist_run_phase(&run_id, "triage", &reason);
        let _ = save(&format!("the result of run {run_id}, ${rc:.4}"), || {
            finish_run(&run_id, 0, 0, rc, saved)
        })
        .await;
        let end = json!({
            "status": status, "reason": reason, "retry": retry, "run_id": run_id,
            "total_fixed": 0, "total_attempted": 0, "cost": rc,
        });
        ending::end(&tx, &run_id, end).await;
        return Ok(RunExecutionResult {
            run_id,
            total_attempted: 0,
            total_fixed: 0,
            cost_usd: rc,
            dry_run: false,
            status: status.into(),
        });
    }

    let _ = tx.send(sse("phase", json!({"phase":"fix"}))).await;
    tell_cost(&tx, &run_cost).await;
    persist_run_phase(&run_id, "patch", "Patch worker wave started");
    let attempted = run_fix_wave(FixWaveInput {
        state: &state,
        req: &req,
        tx: &tx,
        pools,
        fixable: &fixable,
        run_id: &run_id,
        run_cost: &run_cost,
        ai_budget,
        cancel_requested: &active.cancel,
        budget,
        min_conf,
    })
    .await;

    let stopped = active.stopped_by_person().then_some(fixable.len());
    Ok(finalize_run_with_summary(&tx, &run_id, &run_cost, attempted, stopped).await)
}

/// Nothing was scored, so nothing was spent.
async fn end_without_issues(
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    run_id: &str,
    problem: &NotFound,
    dry_run: bool,
) -> RunExecutionResult {
    let NotFound { reason, retry } = problem;
    persist_run_phase(run_id, "discover", reason);
    let _ = save(&format!("the result of run {run_id}"), || {
        finish_run(run_id, 0, 0, 0.0, RunStatus::Failed)
    })
    .await;
    let status = RunStatus::Failed.as_str();
    let end = json!({
        "status": status, "reason": reason, "retry": retry, "run_id": run_id,
        "dry_run": dry_run, "total_fixed": 0, "total_attempted": 0, "cost": 0.0,
    });
    ending::end(tx, run_id, end).await;
    RunExecutionResult {
        run_id: run_id.into(),
        total_attempted: 0,
        total_fixed: 0,
        cost_usd: 0.0,
        dry_run,
        status: status.into(),
    }
}

fn normalized_run_request(mut request: RunRequest) -> RunRequest {
    request.max_repos = request.max_repos.clamp(1, 100);
    request.max_issues = request.max_issues.clamp(1, 100);
    request.concurrency = request.concurrency.clamp(1, 32);
    request.retry_count = request.retry_count.clamp(0, 10);
    request
}

#[cfg(test)]
mod tests {
    use super::{
        claim_active_run, classify_write_eligibility, discovery_query,
        discovery_repository_search_limit, effective_cost_budget, repository_noun, ActiveRunGuard,
        RunRequest,
    };
    use crate::active_run::ActiveRun;
    use patchhive_product_core::contract::TargetSelectionMode;
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    fn configured_cost_budget_is_a_hard_ceiling() {
        assert_eq!(effective_cost_budget(5.0, 1.0), 1.0);
        assert_eq!(effective_cost_budget(0.25, 1.0), 0.25);
        assert_eq!(effective_cost_budget(0.25, 0.0), 0.25);
        assert_eq!(effective_cost_budget(0.0, 1.0), 1.0);
        assert_eq!(effective_cost_budget(0.0, 0.0), 0.0);
    }

    #[tokio::test]
    async fn contended_claim_reports_the_refusal_on_the_run_stream() {
        let active = Arc::new(ActiveRun::default());
        let _held = ActiveRunGuard::claim(active.clone()).expect("first operation");
        let (tx, mut rx) = tokio::sync::mpsc::channel(4);

        let claimed = claim_active_run(active, &tx).await;

        assert!(
            claimed.is_err(),
            "a contended claim must not hand out a guard"
        );
        assert!(
            rx.try_recv().is_ok(),
            "a contended claim must emit a stream event; closing the stream silently leaves the operator with no explanation"
        );
    }

    #[test]
    fn discovery_defaults_are_broad_and_search_beyond_the_output_cap() {
        let request = RunRequest {
            language: "python".to_string(),
            min_stars: 50,
            max_repos: 5,
            max_issues: 10,
            min_fixability_score: 60,
            labels: vec!["bug".to_string()],
            concurrency: 1,
            search_query: String::new(),
            target_repo: String::new(),
            target_selection_mode: Some(TargetSelectionMode::Discovery),
            target_issue: None,
            cost_budget_usd: 0.5,
            retry_count: 3,
            hivecore_mandate_id: None,
            retry_failed: false,
            operation_id: None,
        };

        assert_eq!(
            discovery_query(&request),
            "stars:>50 is:public archived:false language:python"
        );
        assert_eq!(discovery_repository_search_limit(request.max_repos), 50);
        assert_eq!(repository_noun(1), "repository");
        assert_eq!(repository_noun(3), "repositories");
    }

    #[test]
    fn write_eligibility_holds_low_scoring_candidates() {
        let mut issues = vec![
            json!({"id": 1, "fixability_score": 75, "status": "queued"}),
            json!({"id": 2, "fixability_score": 25, "status": "queued"}),
        ];

        let eligible = classify_write_eligibility(&mut issues, true, 60, 10);

        assert_eq!(eligible.len(), 1);
        assert_eq!(eligible[0]["id"], 1);
        assert_eq!(issues[0]["status"], "eligible");
        assert_eq!(issues[1]["status"], "held");
        assert_eq!(
            issues[1]["eligibility_reason"],
            "Below the 60/100 write eligibility threshold."
        );
    }

    #[test]
    fn write_eligibility_fails_closed_without_scout_scores() {
        let mut issues = vec![json!({
            "id": 1,
            "fixability_score": 100,
            "status": "queued"
        })];

        let eligible = classify_write_eligibility(&mut issues, false, 0, 10);

        assert!(eligible.is_empty());
        assert_eq!(issues[0]["status"], "held");
    }
}
