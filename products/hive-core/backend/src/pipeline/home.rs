//! What Tendwright's front page and sidebar show. One small answer, read often, made only
//! from what is already stored. It asks no product anything.

use axum::{extract::State, Json};
use patchhive_product_core::{
    activity::{self, Job},
    approvals::{ApprovalRecord, ApprovalState},
    contract::{ProductRunSummary, RunLifecycleStatus},
    hivecore_kernel::{PauseLifecycle, PauseTarget},
};
use serde::Serialize;

use crate::{
    db,
    engagements::{load_engagements, EngagementLifecycle, MaintainerEngagement},
    models::{
        ok, ApiEnvelope, Observation, ProductHealthStatus, ProductRuntimeItem, RunCounts,
        SuiteSnapshotCycleState,
    },
    state::AppState,
};

use super::overview::materialized_runtime_products;

/// `value` is null when it could not be read. The page says so, and never shows a zero.
type Readable<T> = Option<T>;

#[derive(Serialize)]
pub struct Home {
    /// When the products were last asked.
    observed_at: Option<String>,
    products: Vec<HomeProduct>,
    /// The jobs that run at this moment, oldest first.
    working: Vec<Job>,
    /// The newest runs of every product, newest first.
    runs: Vec<HomeRun>,
    approvals: Readable<Vec<HomeApproval>>,
    messages: Readable<Vec<HomeMessage>>,
    /// Why all work is paused, or an empty text when it is not.
    pause: Readable<String>,
    /// Why the emergency stop is on, or an empty text when it is not.
    emergency_stop: Readable<String>,
}

#[derive(Serialize)]
struct HomeProduct {
    slug: String,
    /// The operator uses it. One that this server does not run is left out altogether.
    enabled: bool,
    status: ProductHealthStatus,
    latency_ms: Option<u64>,
    counts: Readable<RunCounts>,
}

#[derive(Serialize)]
struct HomeRun {
    product: String,
    id: String,
    lifecycle_status: RunLifecycleStatus,
    /// The product's own word, for a state that the suite has no word for.
    status: String,
    title: String,
    summary: String,
    /// Empty when the run is not about one repository.
    repository: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
struct HomeApproval {
    id: String,
    product: String,
    action: String,
    repository: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
struct HomeMessage {
    id: String,
    product: String,
    repository: String,
    number: i64,
    author: String,
    received_at: String,
}

pub async fn home(State(state): State<AppState>) -> Json<ApiEnvelope<Home>> {
    let items: Vec<_> = materialized_runtime_products(&state)
        .into_iter()
        .filter(|item| crate::serves(&item.slug))
        .collect();
    let mut runs: Vec<_> = items
        .iter()
        .filter(|item| item.enabled)
        .flat_map(|item| item.recent_runs.iter().map(|run| (&item.slug, run)))
        // A dispatch and the run that came of it are one job, and the run says more.
        .filter(|(_, run)| run.raw["made_run"].is_null())
        .map(|(slug, run)| home_run(slug, run))
        .collect();
    runs.sort_by(|left, right| right.created_at.cmp(&left.created_at));
    let observed_at = match db::latest_suite_snapshot_cycle() {
        Ok(Some(cycle)) => match cycle.lifecycle {
            SuiteSnapshotCycleState::Succeeded { completed_at, .. } => Some(completed_at),
            _ => None,
        },
        _ => None,
    };
    Json(ok(Home {
        observed_at,
        products: items.iter().map(home_product).collect(),
        working: activity::current(),
        runs,
        approvals: readable("approvals", db::approvals(100)).map(waiting_approvals),
        messages: readable("maintainer messages", load_engagements(200)).map(waiting_messages),
        pause: readable("pauses", db::pause_records()).map(|records| {
            records
                .into_iter()
                .find_map(|record| match (record.target, record.lifecycle) {
                    (PauseTarget::Suite, PauseLifecycle::Paused { reason, .. }) => Some(reason),
                    _ => None,
                })
                .unwrap_or_default()
        }),
        emergency_stop: readable("the emergency stop", db::emergency_stop_order()).map(|order| {
            order
                .filter(|order| order.is_on())
                .map(|order| order.reason)
                .unwrap_or_default()
        }),
    }))
}

fn readable<T, E: std::fmt::Display>(what: &str, result: Result<T, E>) -> Readable<T> {
    result
        .inspect_err(|error| tracing::error!(%error, "could not read {what} for the front page"))
        .ok()
}

fn home_product(item: &ProductRuntimeItem) -> HomeProduct {
    HomeProduct {
        slug: item.slug.clone(),
        enabled: item.enabled,
        status: item.health.status,
        latency_ms: match &item.health.health_endpoint {
            Observation::Observed { value } => Some(value.latency_ms),
            _ => None,
        },
        counts: match &item.health.runs {
            Observation::Observed { value } => value.counts,
            _ => None,
        },
    }
}

fn home_run(product: &str, run: &ProductRunSummary) -> HomeRun {
    HomeRun {
        product: product.into(),
        id: run.id.clone(),
        lifecycle_status: run.lifecycle_status.clone(),
        status: run.status.clone(),
        title: run.title.clone(),
        summary: run.summary.clone(),
        repository: repository_of(run),
        created_at: run.created_at.clone(),
    }
}

pub(super) fn repository_of(run: &ProductRunSummary) -> Option<String> {
    ["repo", "repository", "target_repo"]
        .iter()
        .find_map(|key| run.raw.get(key)?.as_str())
        .filter(|name| {
            let mut parts = name.split('/');
            let named = |part: Option<&str>| part.is_some_and(|part| !part.trim().is_empty());
            named(parts.next()) && named(parts.next()) && parts.next().is_none()
        })
        .map(str::to_owned)
}

fn waiting_approvals(approvals: Vec<ApprovalRecord>) -> Vec<HomeApproval> {
    approvals
        .into_iter()
        .filter(|approval| matches!(approval.lifecycle, ApprovalState::Pending { .. }))
        .map(|approval| HomeApproval {
            id: approval.id,
            product: approval.subject.product,
            action: approval.subject.action_label,
            repository: approval.subject.repository,
            created_at: approval.created_at,
        })
        .collect()
}

fn waiting_messages(messages: Vec<MaintainerEngagement>) -> Vec<HomeMessage> {
    messages
        .into_iter()
        .filter(|message| {
            matches!(
                message.lifecycle,
                EngagementLifecycle::AwaitingOperator { .. }
            )
        })
        .map(|message| HomeMessage {
            id: message.id,
            product: message.owner_product,
            repository: message.repository,
            number: message.artifact_number,
            author: message.author_login,
            received_at: message.received_at,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Utc};

    fn run(hours_ago: i64, lifecycle_status: RunLifecycleStatus) -> ProductRunSummary {
        ProductRunSummary {
            id: "run".into(),
            lifecycle_status,
            status: String::new(),
            title: String::new(),
            summary: String::new(),
            created_at: (Utc::now() - Duration::hours(hours_ago)).to_rfc3339(),
            updated_at: String::new(),
            detail_path: String::new(),
            raw: serde_json::Value::Null,
        }
    }

    #[test]
    fn names_a_repository_only_when_the_run_has_one() {
        let of = |raw| {
            let mut run = run(0, RunLifecycleStatus::Completed);
            run.raw = raw;
            repository_of(&run)
        };
        assert_eq!(
            of(serde_json::json!({ "repo": "acme/calc" })).as_deref(),
            Some("acme/calc")
        );
        assert_eq!(of(serde_json::json!({ "repo": "/home/user/calc" })), None);
        assert_eq!(of(serde_json::json!({ "top_repo": "acme/calc" })), None);
    }

    #[test]
    fn counts_the_last_day_and_says_when_the_list_is_too_short_for_it() {
        use RunLifecycleStatus::{Completed, Failed, Queued, Running};
        let runs = [
            run(0, Running),
            run(1, Failed),
            run(2, Completed),
            run(30, Failed),
            run(50, Queued),
        ];
        let expected = RunCounts {
            running: 1,
            waiting: 1,
            started: 3,
            completed: 1,
            failed: 1,
            failed_in_a_row: 1,
            at_least: false,
        };
        assert_eq!(RunCounts::of(&runs, 25, Utc::now()), expected);

        // A success or a day without runs ends a streak. The order of the list does not matter.
        let streak = [
            run(3, Failed),
            run(1, Failed),
            run(0, Running),
            run(5, Completed),
            run(2, Failed),
        ];
        assert_eq!(RunCounts::of(&streak, 25, Utc::now()).failed_in_a_row, 3);

        let mut busy = vec![run(1, Completed); 30];
        assert!(RunCounts::of(&busy, 25, Utc::now()).at_least);
        busy.push(run(25, Completed));
        assert!(!RunCounts::of(&busy, 25, Utc::now()).at_least);
    }
}
