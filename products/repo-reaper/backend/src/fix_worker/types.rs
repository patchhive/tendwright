// types.rs — Shared types, agent selection, scope builders

use anyhow::Result as AnyhowResult;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use crate::state::AgentConfig;

use super::sse::sse_ev;

pub type Tx =
    tokio::sync::mpsc::Sender<Result<axum::response::sse::Event, std::convert::Infallible>>;

#[derive(Clone)]
pub struct FixParams {
    pub retry_count: usize,
    pub min_conf: i32,
    pub run_id: String,
    pub cancel_requested: Arc<AtomicBool>,
    pub hivecore_mandate_id: Option<String>,
}

#[derive(Clone)]
pub struct FixAgentPools {
    pub judges: Vec<AgentConfig>,
    pub reapers: Vec<AgentConfig>,
    pub smiths: Vec<AgentConfig>,
    pub gatekeepers: Vec<AgentConfig>,
}

#[derive(Clone)]
pub struct FixRunContext {
    pub agents: Arc<FixAgentPools>,
    pub sem: Arc<tokio::sync::Semaphore>,
    pub process_sem: Arc<tokio::sync::Semaphore>,
    pub params: FixParams,
    pub tx: Tx,
    pub http: reqwest::Client,
}

pub struct FixIssueJob {
    pub issue: Value,
    pub idx: usize,
    pub context: FixRunContext,
}

#[derive(Clone)]
pub struct FixAgents {
    pub judge: Option<AgentConfig>,
    pub reaper: AgentConfig,
    pub smith: Option<AgentConfig>,
    pub gatekeeper: AgentConfig,
}

pub struct IssueScope {
    pub repo: String,
    pub issue_num: i64,
    pub branch: String,
    pub work_path: PathBuf,
}

pub struct CodeSelection {
    pub selected_files: Vec<String>,
    pub codebase: String,
}

pub struct SmithReviewOutcome {
    pub final_patch: String,
    pub smith_note: String,
}

pub fn work_dir() -> PathBuf {
    PathBuf::from(std::env::var("REAPER_WORK_DIR").unwrap_or_else(|_| "/tmp/repo-reaper".into()))
}

pub fn cancelled(params: &FixParams) -> bool {
    params.cancel_requested.load(Ordering::SeqCst)
}

pub fn pick_fix_agents(
    idx: usize,
    judges: &[AgentConfig],
    reapers: &[AgentConfig],
    smiths: &[AgentConfig],
    gatekeepers: &[AgentConfig],
) -> AnyhowResult<FixAgents> {
    if reapers.is_empty() {
        anyhow::bail!("no reaper agents configured — at least one reaper is required");
    }
    if judges.is_empty() {
        anyhow::bail!("no judge agents configured — at least one judge is required");
    }
    if smiths.is_empty() {
        anyhow::bail!("no smith agents configured — at least one smith is required");
    }

    let judge_idx = idx % judges.len().max(1);
    let reaper_idx = idx % reapers.len().max(1);
    let smith_idx = idx % smiths.len().max(1);
    let gatekeeper_idx = idx % gatekeepers.len().max(1);

    Ok(FixAgents {
        judge: judges.get(judge_idx).cloned(),
        reaper: reapers[reaper_idx].clone(),
        smith: smiths.get(smith_idx).cloned(),
        gatekeeper: gatekeepers
            .get(gatekeeper_idx)
            .cloned()
            .unwrap_or_else(|| reapers[reaper_idx.min(reapers.len().saturating_sub(1))].clone()),
    })
}

pub fn build_issue_scope(issue: &Value) -> IssueScope {
    let repo = issue["repo"].as_str().unwrap_or("").to_string();
    let issue_num = issue["number"].as_i64().unwrap_or(0);
    let branch = format!("reaper/issue-{issue_num}");
    let work_path = work_dir().join(format!("{}-{issue_num}", repo.replace('/', "__")));

    IssueScope {
        repo,
        issue_num,
        branch,
        work_path,
    }
}

pub fn build_attempt_target(issue: &Value) -> crate::db::IssueAttemptTarget {
    crate::db::IssueAttemptTarget {
        repo: issue["repo"].as_str().unwrap_or("").to_string(),
        issue_number: issue["number"].as_i64().unwrap_or(0),
        issue_title: issue["title"].as_str().unwrap_or("").to_string(),
        issue_url: issue["url"].as_str().unwrap_or("").to_string(),
    }
}

pub fn cfg(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}

pub async fn cleanup_work_path(work_path: &PathBuf) {
    if work_path.exists() {
        let _ = tokio::fs::remove_dir_all(work_path).await;
    }
}

pub struct AttemptFinisher<'a> {
    pub tx: &'a Tx,
    pub issue: &'a Value,
    pub attempt_id: &'a str,
    pub started_at: &'a std::time::Instant,
    pub work_path: &'a PathBuf,
    /// What the issue said before the attempt, if GitHub could tell.
    pub issue_version: Option<String>,
}

impl AttemptFinisher<'_> {
    pub async fn remember_failure(&self, reason: &str) {
        crate::failed_issues::remember(self.attempt_id, self.issue_version.as_deref(), reason)
            .await;
    }

    pub async fn skipped(
        &self,
        reason: &str,
        cost: f64,
        patch_diff: Option<&str>,
        confidence: i32,
    ) {
        self.skipped_with_error(reason, None, cost, patch_diff, confidence)
            .await;
    }

    pub async fn skipped_with_error(
        &self,
        reason: &str,
        error_msg: Option<&str>,
        cost: f64,
        patch_diff: Option<&str>,
        confidence: i32,
    ) {
        let _ = crate::db::save(
            &format!("skipped attempt {}, ${cost:.4}", self.attempt_id),
            || {
                crate::db::finish_attempt(crate::db::IssueAttemptFinish {
                    attempt_id: self.attempt_id,
                    status: crate::db::IssueAttemptStatus::Skipped,
                    pr_url: None,
                    pr_number: None,
                    cost_usd: cost,
                    patch_diff,
                    error_msg,
                    skip_reason: Some(reason),
                    duration_seconds: Some(self.started_at.elapsed().as_secs_f64()),
                    confidence,
                })
            },
        )
        .await;
        self.remember_failure(reason).await;
        let _ = self
            .tx
            .send(sse_ev(
                "issue_result",
                serde_json::json!({"id":self.issue["id"],"status":"skipped","reason":reason}),
            ))
            .await;
        cleanup_work_path(self.work_path).await;
    }

    pub async fn error(&self, error: &str, cost: f64, confidence: i32) {
        let _ = crate::db::save(
            &format!("failed attempt {}, ${cost:.4}", self.attempt_id),
            || {
                crate::db::finish_attempt(crate::db::IssueAttemptFinish {
                    attempt_id: self.attempt_id,
                    status: crate::db::IssueAttemptStatus::Error,
                    pr_url: None,
                    pr_number: None,
                    cost_usd: cost,
                    patch_diff: None,
                    error_msg: Some(error),
                    skip_reason: None,
                    duration_seconds: Some(self.started_at.elapsed().as_secs_f64()),
                    confidence,
                })
            },
        )
        .await;
        let _ = self
            .tx
            .send(sse_ev(
                "issue_result",
                serde_json::json!({"id":self.issue["id"],"status":"error"}),
            ))
            .await;
        cleanup_work_path(self.work_path).await;
    }
}
