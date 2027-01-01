use patchhive_product_core::{
    approvals::ApprovalOrigin,
    hivecore_kernel::{evaluate_autonomy, AdmissionDecision, AutonomyLevel},
};
use serde::Serialize;
use serde_json::{json, Value};

use crate::{
    conductor::{WorkClaim, WorkLifecycle},
    db,
    models::DispatchActionResponse,
    pipeline::{dispatch::dispatch_with_approval, governance::observe_github_rate},
    state::AppState,
    verdict,
};

const WORK_LEASE_SECONDS: u32 = 900;

/// The field of a request that holds its hard limit on AI spending, in dollars.
const COST_LIMIT: &str = "cost_budget_usd";

/// The actions that use AI and stop at a limit that comes with the request.
fn takes_cost_limit(product: &str, action: &str) -> bool {
    product == "repo-reaper" && matches!(action, "run" | "dry_run" | "maintainer_follow_up")
}

/// Put the limit in the request. A product that could ignore it does not get one.
fn hold_to(input: &mut Value, product: &str, action: &str, limit_cents: u64) {
    if let (true, Some(input)) = (takes_cost_limit(product, action), input.as_object_mut()) {
        input.insert(COST_LIMIT.into(), (limit_cents as f64 / 100.0).into());
    }
}

/// The limit inside a request that someone approved.
pub fn approved_limit_cents(payload: &Value) -> Option<u64> {
    let dollars = payload[COST_LIMIT].as_f64()?;
    (dollars.is_finite() && dollars > 0.0).then(|| (dollars * 100.0).round().max(1.0) as u64)
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkCycleReport {
    pub claimed: u32,
    pub settled: u32,
    pub deferred: u32,
    pub failed: u32,
}

pub async fn run_once(state: &AppState, limit: u32) -> WorkCycleReport {
    let mut report = WorkCycleReport {
        claimed: 0,
        settled: 0,
        deferred: 0,
        failed: 0,
    };
    for _ in 0..limit.clamp(1, 10) {
        let claim = match db::claim_next_work(WORK_LEASE_SECONDS) {
            Ok(Some(claim)) => claim,
            Ok(None) => break,
            Err(error) => {
                tracing::error!(%error, "could not claim HiveCore work");
                report.failed += 1;
                break;
            }
        };
        report.claimed += 1;
        match execute_claim(state, claim).await {
            WorkSettlement::Settled => report.settled += 1,
            WorkSettlement::Deferred => report.deferred += 1,
            WorkSettlement::Failed => report.failed += 1,
        }
    }
    report
}

enum WorkSettlement {
    Settled,
    Deferred,
    Failed,
}

async fn execute_claim(state: &AppState, claim: WorkClaim) -> WorkSettlement {
    let item = &claim.item;
    let mandate = match item.proposal.mandate_id.as_deref() {
        Some(id) => match db::mandate(id) {
            Ok(Some(mandate)) if mandate.lifecycle.is_active() => Some(mandate),
            Ok(Some(_)) => {
                return settle_blocked(&claim, "The originating mandate is not active.", true)
            }
            Ok(None) => {
                return settle_blocked(&claim, "The originating mandate no longer exists.", false)
            }
            Err(error) => {
                return settle_blocked(
                    &claim,
                    &format!("The originating mandate could not be read: {error}"),
                    true,
                )
            }
        },
        None => None,
    };
    let requested = mandate
        .as_ref()
        .map(|value| value.config.requested_autonomy)
        .unwrap_or(AutonomyLevel::Propose);
    let mut autonomy = evaluate_autonomy(requested, &db::smoke_authority());
    if db::reputation_summary().is_ok_and(|summary| summary.slowdown_active)
        && autonomy.effective > AutonomyLevel::Propose
    {
        autonomy.effective = AutonomyLevel::Propose;
        autonomy.demotion_reason =
            Some("The rolling PR-outcome reputation governor is slowing autonomous writes.".into());
    }
    if autonomy.effective == AutonomyLevel::Observe {
        return settle_blocked(
            &claim,
            autonomy
                .demotion_reason
                .as_deref()
                .unwrap_or("Smoke evidence has not earned work dispatch authority."),
            true,
        );
    }

    let repository = &item.proposal.identity.repository;
    match db::blocking_pauses(
        Some(&item.proposal.proposed_dispatch.product_slug),
        item.proposal.mandate_id.as_deref(),
        Some(repository),
    ) {
        Ok(pauses) if pauses.is_empty() => {}
        Ok(pauses) => {
            let scopes = pauses
                .iter()
                .map(|pause| pause.target.storage_key())
                .collect::<Vec<_>>()
                .join(", ");
            return settle_blocked(
                &claim,
                &format!("Durable pause authority blocks: {scopes}."),
                true,
            );
        }
        Err(error) => {
            return settle_blocked(
                &claim,
                &format!("Pause authority could not be read: {error}"),
                true,
            )
        }
    }

    let github_rate = observe_github_rate(state, crate::models::now_rfc3339()).await;
    let resources = match db::claim_work_resources(item, github_rate, None, WORK_LEASE_SECONDS) {
        Ok(Ok(resources)) => resources,
        Ok(Err((admission, evidence))) => {
            let reason = format!(
                "Resource admission denied: {}",
                admission_reason(&admission)
            );
            let now = chrono::Utc::now();
            return settle_claim(
                &claim,
                WorkLifecycle::Blocked {
                    reason: reason.clone(),
                    blocked_at: now.to_rfc3339(),
                    retryable: true,
                    next_attempt_at: Some((now + chrono::Duration::minutes(5)).to_rfc3339()),
                },
                "blocked",
                json!({"reason": reason, "admission": admission, "evidence": evidence}),
            );
        }
        Err(error) => {
            return settle_blocked(
                &claim,
                &format!("Resource admission could not be evaluated: {error}"),
                true,
            )
        }
    };

    let mut action_id = item.proposal.proposed_dispatch.action_id.clone();
    if autonomy.effective == AutonomyLevel::Propose
        && item.proposal.proposed_dispatch.product_slug == "repo-reaper"
        && action_id == "run"
    {
        action_id = "dry_run".into();
    }
    let (heartbeat_stop, mut heartbeat_stopped) = tokio::sync::oneshot::channel();
    let heartbeat_work_item_id = item.id.clone();
    let heartbeat_claim_id = claim.claim_id.clone();
    let heartbeat_resources = resources.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut heartbeat_stopped => break,
                _ = tokio::time::sleep(std::time::Duration::from_secs(60)) => {
                    match db::renew_work_claim_resources(
                        &heartbeat_work_item_id,
                        &heartbeat_claim_id,
                        &heartbeat_resources,
                        WORK_LEASE_SECONDS,
                    ) {
                        Ok(true) => {}
                        Ok(false) => break,
                        // The lease holds for a while, so the next round may still renew it.
                        Err(error) => {
                            tracing::error!(work_item_id = %heartbeat_work_item_id, %error, "could not renew work resource lease");
                        }
                    }
                }
            }
        }
    });
    let mut dispatch_input = item.proposal.proposed_dispatch.input.clone();
    if let (Some(mandate_id), Some(input)) = (
        item.proposal.mandate_id.as_ref(),
        dispatch_input.as_object_mut(),
    ) {
        input.insert(
            "hivecore_mandate_id".into(),
            serde_json::Value::String(mandate_id.clone()),
        );
    }
    let has_hard_limit = mandate
        .as_ref()
        .is_some_and(|mandate| mandate.config.limits.run_limit_cents().is_some());
    if has_hard_limit {
        hold_to(
            &mut dispatch_input,
            &item.proposal.proposed_dispatch.product_slug,
            &action_id,
            resources.reserved_ai_cents,
        );
    }
    // What is approved is this issue, not whichever one the product likes best.
    if item.proposal.proposed_dispatch.product_slug == "repo-reaper" {
        if let (Some(number), Some(input)) = (
            item.proposal.identity.issue_number(),
            dispatch_input.as_object_mut(),
        ) {
            input.insert("target_issue".into(), number.into());
        }
    }
    let response = dispatch_with_approval(
        state,
        &item.proposal.proposed_dispatch.product_slug,
        &action_id,
        dispatch_input,
        ApprovalOrigin::WorkItem {
            work_item_id: item.id.clone(),
        },
        None,
    )
    .await;
    let _ = heartbeat_stop.send(());

    match response {
        Ok(DispatchActionResponse::ApprovalRequired { approval }) => {
            let _ = db::settle_work_resources(&resources, None, "Waiting for operator approval");
            let lifecycle = WorkLifecycle::AwaitingApproval {
                approval_id: approval.id.clone(),
                requested_at: crate::models::now_rfc3339(),
            };
            settle_claim(
                &claim,
                lifecycle,
                "approval_requested",
                json!({"approval": approval, "admission": resources.admission, "evidence": resources.evidence}),
            )
        }
        Ok(DispatchActionResponse::Dispatched { event, .. }) => {
            let charged = verdict::charged_cents(&event, resources.reserved_ai_cents);
            let _ = db::settle_work_resources(&resources, charged, "Dispatch settled");
            let lifecycle = verdict::lifecycle(&action_id, &event);
            let settled = match lifecycle.kind() {
                state @ ("blocked" | "failed") => state,
                _ => "dispatch_settled",
            }
            .to_string();
            settle_claim(
                &claim,
                lifecycle,
                &settled,
                json!({"event": event, "normalized_response": verdict::answer(&event.response_json), "admission": resources.admission, "evidence": resources.evidence}),
            )
        }
        Ok(DispatchActionResponse::PersistenceUncertain {
            event,
            persistence_errors,
            ..
        }) => {
            let charged = verdict::charged_cents(&event, resources.reserved_ai_cents);
            let _ = db::settle_work_resources(
                &resources,
                charged,
                "Dispatch persistence outcome uncertain",
            );
            settle_failed(
                &claim,
                &event.error,
                false,
                json!({"event": event, "persistence_errors": persistence_errors}),
            )
        }
        Err((status, body)) => {
            let _ = db::settle_work_resources(&resources, None, "Dispatch failed");
            settle_failed(
                &claim,
                &format!("HiveCore dispatch returned {status}: {}", body.0.status),
                // Every Err is raised before the request is sent, so nothing ran.
                status.is_server_error(),
                serde_json::to_value(body.0).unwrap_or(Value::Null),
            )
        }
    }
}

fn admission_reason(decision: &AdmissionDecision) -> String {
    match decision {
        AdmissionDecision::Admitted { .. } => "admitted".into(),
        AdmissionDecision::Denied { denial } => denial.reasons.join(" "),
    }
}

fn settle_blocked(claim: &WorkClaim, reason: &str, retryable: bool) -> WorkSettlement {
    let now = chrono::Utc::now();
    settle_claim(
        claim,
        WorkLifecycle::Blocked {
            reason: reason.into(),
            blocked_at: now.to_rfc3339(),
            retryable,
            next_attempt_at: retryable.then(|| (now + chrono::Duration::minutes(5)).to_rfc3339()),
        },
        "blocked",
        json!({"reason": reason}),
    )
}

fn settle_failed(
    claim: &WorkClaim,
    reason: &str,
    retryable: bool,
    evidence: Value,
) -> WorkSettlement {
    let now = chrono::Utc::now();
    settle_claim(
        claim,
        WorkLifecycle::Failed {
            reason: reason.into(),
            failed_at: now.to_rfc3339(),
            retryable,
            next_attempt_at: retryable.then(|| (now + chrono::Duration::minutes(5)).to_rfc3339()),
        },
        "failed",
        evidence,
    )
}

fn settle_claim(
    claim: &WorkClaim,
    lifecycle: WorkLifecycle,
    event: &str,
    evidence: Value,
) -> WorkSettlement {
    match db::settle_work_claim(&claim.item.id, &claim.claim_id, lifecycle, event, &evidence) {
        Ok(Some(_)) if event == "blocked" => WorkSettlement::Deferred,
        Ok(Some(_)) => WorkSettlement::Settled,
        Ok(None) => WorkSettlement::Failed,
        Err(error) => {
            tracing::error!(work_item_id = %claim.item.id, %error, "could not settle work claim");
            WorkSettlement::Failed
        }
    }
}

static BACKGROUND_LOOP_STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();

pub fn start_background_loop() {
    if BACKGROUND_LOOP_STARTED.set(()).is_err() {
        return;
    }
    tokio::spawn(async {
        let state = AppState::new();
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let report = run_once(&state, 3).await;
            if let Err(error) = db::reconcile_pause_drains() {
                tracing::error!(%error, "could not reconcile pause drain state");
            }
            if report.claimed > 0 {
                tracing::info!(?report, "HiveCore work cycle settled");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_approved_limit_is_read_from_the_exact_request() {
        for (limit, cents) in [
            (json!(2.5), Some(250)),
            (json!(0.001), Some(1)),
            (json!(0), None),
            (json!("2"), None),
            (Value::Null, None),
        ] {
            assert_eq!(approved_limit_cents(&json!({COST_LIMIT: limit})), cents);
        }
        for action in ["run", "dry_run", "maintainer_follow_up"] {
            let mut input = json!({});
            hold_to(&mut input, "repo-reaper", action, 250);
            assert_eq!(approved_limit_cents(&input), Some(250), "{action}");
        }
        let mut scan = json!({});
        hold_to(&mut scan, "signal-hive", "run", 250);
        assert_eq!(scan, json!({}));
    }

    #[test]
    fn a_mandate_from_before_the_limit_gets_one() {
        let old = json!({"pr_budget": 3, "cost_budget_cents_per_day": 500, "per_owner_open_prs": 1, "cooldown_after_close_days": 14});
        let mut limits: crate::conductor::MandateLimits = serde_json::from_value(old).unwrap();
        assert_eq!(limits.run_limit_cents(), Some(100));
        limits.cost_budget_cents_per_day = 30;
        assert_eq!(limits.run_limit_cents(), Some(30));
        limits.run_cost_limit_cents = 0;
        assert_eq!(limits.run_limit_cents(), None);
    }
}
