// sse.rs — SSE event helpers for agent logging and status

use axum::response::sse::Event;
use chrono::Utc;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::future::Future;

use crate::state::AgentConfig;

tokio::task_local! {
    /// The issue that this task works on.
    static ISSUE: Value;
}

/// Everything that an agent says and does in `work` names `issue`. Agents work on several
/// issues at once, and a reader has to tell them apart.
pub async fn on_issue<T>(issue: &Value, work: impl Future<Output = T>) -> T {
    let issue = json!({ "id": issue["id"], "repo": issue["repo"], "number": issue["number"] });
    ISSUE.scope(issue, work).await
}

fn with_issue(mut event: Value) -> Value {
    if let Ok(issue) = ISSUE.try_with(Value::clone) {
        event["issue"] = issue;
    }
    event
}

pub fn sse_ev(event: &str, data: Value) -> Result<Event, Infallible> {
    Ok(Event::default().event(event).data(data.to_string()))
}

pub fn sse(event: &str, data: Value) -> Result<Event, Infallible> {
    sse_ev(event, data)
}

pub fn ts() -> String {
    Utc::now().format("%H:%M:%S").to_string()
}

pub fn alog(agent: &AgentConfig, msg: &str, kind: &str) -> Result<Event, Infallible> {
    sse_ev(
        "agent_log",
        with_issue(json!({
            "agent_id": agent.id, "agent": agent.name, "role": agent.role,
            "msg": msg, "type": kind, "ts": ts()
        })),
    )
}

pub fn astatus(agent_id: &str, status: &str, task: &str) -> Result<Event, Infallible> {
    sse_ev(
        "agent_status",
        with_issue(json!({"agent_id": agent_id, "status": status, "task": task})),
    )
}
