//! How an action ended, when HiveCore did not hear it: it was restarted, or the answer was cut
//! off. HiveCore asks the product, and never sends the action again by itself.

use std::time::Duration;

use chrono::{DateTime, Utc};
use patchhive_product_core::{
    approvals::{ApprovalOrigin, ApprovalState},
    contract::UNKNOWN_OPERATION,
};
use reqwest::StatusCode;
use serde_json::{json, Value};

use super::{
    authorized_get, resolve_api_url, suite_runs::record_approved_dispatch, ProductStoredAuth,
};
use crate::{
    db,
    models::{now_rfc3339, ApprovalConsumptionOutcome, ProductActionEvent},
    state::{product_catalog, AppState},
    verdict::{self, Verdict},
};

/// A product that got the action answers for it at once. This is only for one that is slow.
const START_WITHIN_MINUTES: i64 = 10;
/// A little longer than RepoReaper keeps asking GitHub.
const GIVE_UP_AFTER_DAYS: i64 = 8;
const RESTARTED: &str = "HiveCore stopped before it heard how this ended.";

/// What the approval says about an action that was sent.
pub(super) fn consumption(event: &ProductActionEvent) -> ApprovalConsumptionOutcome {
    let reason = event.error.clone();
    match (event.status.as_str(), event.remote_status) {
        (verdict::DISPATCHED, status) => ApprovalConsumptionOutcome::Accepted {
            remote_status: status.unwrap_or(200),
        },
        (verdict::REFUSED | verdict::FAILED, remote_status) => {
            ApprovalConsumptionOutcome::Rejected {
                remote_status,
                reason,
            }
        }
        _ => ApprovalConsumptionOutcome::Uncertain { reason },
    }
}

/// Bring everything that waits for this action in line with how it ended.
fn settle(event: &ProductActionEvent, approval_id: &str, what: &str) -> anyhow::Result<()> {
    if !approval_id.is_empty() {
        db::consume_approval(approval_id, &event.id, consumption(event), &now_rfc3339())?;
        let origin = db::approval(approval_id)?.map(|approval| approval.subject.origin);
        if let Some(ApprovalOrigin::SuiteRun { run_id }) = origin {
            // The run is only a report. Without it, the rest must still be settled.
            if let Err(error) = record_approved_dispatch(&run_id, approval_id, event, true) {
                tracing::warn!(run_id, "could not update the suite run: {error}");
            }
        }
    }
    let lifecycle = verdict::lifecycle(&event.action_id, event);
    let evidence = json!({ "event": event });
    db::settle_work_action(approval_id, &event.id, lifecycle, what, &evidence)?;
    // Last, so that a crash before it repeats all of the above.
    db::record_action_event(event)?;
    if event.status != verdict::UNCERTAIN {
        db::stop_following(&event.id)?;
    }
    Ok(())
}

/// Sort out what the last stop interrupted. Nothing is being sent yet.
pub(crate) fn after_restart() -> anyhow::Result<()> {
    // What fails here is tried again at the next start. It must not keep HiveCore from starting.
    for (event, approval_id) in db::interrupted_actions()? {
        let id = event.id.clone();
        if let Err(error) = interrupted(event, &approval_id) {
            tracing::error!(
                event_id = id,
                "could not settle an interrupted action: {error:#}"
            );
        }
    }
    for (item, approval_id) in db::work_awaiting_approval()? {
        if let Err(error) = left_behind(&item.id, &approval_id) {
            tracing::error!(
                work_item_id = item.id,
                "could not settle its approval: {error:#}"
            );
        }
    }
    Ok(())
}

/// An action that was on its way.
fn interrupted(mut event: ProductActionEvent, approval_id: &str) -> anyhow::Result<()> {
    let approval = db::approval(approval_id)?;
    let sent = approval.as_ref().is_none_or(|approval| {
        matches!(
            approval.lifecycle,
            ApprovalState::Consuming { .. } | ApprovalState::Consumed { .. }
        )
    });
    if !sent {
        event.status = verdict::FAILED.into();
        event.error = "HiveCore stopped before it sent this. Its approval was not used.".into();
        db::record_action_event(&event)?;
        return Ok(db::stop_following(&event.id)?);
    }
    event.status = verdict::UNCERTAIN.into();
    event.error = RESTARTED.into();
    let origin = approval.map(|approval| approval.subject.origin);
    if let Some(ApprovalOrigin::WorkItem { work_item_id }) = origin {
        let cents = |reserved| verdict::charged_cents(&event, reserved);
        db::charge_abandoned_work(&work_item_id, cents, RESTARTED)?;
    }
    settle(&event, approval_id, "dispatch_interrupted")
}

/// Work whose approval was used, while the stop came before the work heard of it.
fn left_behind(work_item_id: &str, approval_id: &str) -> anyhow::Result<()> {
    let Some(approval) = db::approval(approval_id)? else {
        return Ok(());
    };
    let event = match &approval.lifecycle {
        ApprovalState::Consumed { event_id, .. } => db::action_event(event_id)?,
        ApprovalState::Consuming { .. } => None,
        _ => return Ok(()),
    };
    if let Some(event) = event {
        return settle(&event, approval_id, "approved_dispatch_settled");
    }
    // Versions before this one did not save what they were about to send.
    let failed = crate::conductor::WorkLifecycle::Failed {
        reason: RESTARTED.into(),
        failed_at: now_rfc3339(),
        retryable: false,
        next_attempt_at: None,
    };
    let outcome = ApprovalConsumptionOutcome::Uncertain {
        reason: RESTARTED.into(),
    };
    db::consume_approval(approval_id, "", outcome, &now_rfc3339())?;
    let evidence = json!({ "work_item_id": work_item_id, "reason": RESTARTED });
    db::settle_work_action(approval_id, "", failed, "dispatch_interrupted", &evidence)?;
    Ok(())
}

/// What the product says about an action, or None if it does not know yet.
fn understand(status: StatusCode, body: Value, age: chrono::Duration) -> Option<(Verdict, Value)> {
    if status == StatusCode::NOT_FOUND
        && body["error"] == UNKNOWN_OPERATION
        && age > chrono::Duration::minutes(START_WITHIN_MINUTES)
    {
        let verdict = Verdict {
            status: verdict::REFUSED,
            reason: "The product never started this, so nothing happened.".into(),
        };
        return Some((verdict, json!({ "retry": true, "cost": 0 })));
    }
    let ending = body.get("ending").filter(|ending| ending.is_object())?;
    let verdict = verdict::of_ending(ending);
    let known = status.is_success() && verdict.status != verdict::UNCERTAIN;
    known.then(|| (verdict, ending.clone()))
}

async fn ask(state: &AppState, event: &ProductActionEvent) -> anyhow::Result<(StatusCode, Value)> {
    let definition = product_catalog()
        .iter()
        .find(|product| product.slug == event.product_slug)
        .ok_or_else(|| anyhow::anyhow!("{} is not a product", event.product_slug))?;
    let overrides = db::read_product_overrides()?;
    let settings = overrides.get(&definition.slug);
    let auth = ProductStoredAuth::for_product(definition, settings);
    let url = resolve_api_url(settings.map(|item| item.api_url.as_str()), definition);
    let url = format!(
        "{}/runs/by-operation/{}",
        url.trim_end_matches('/'),
        event.id
    );
    let answer = authorized_get(&state.client, &url, &auth).send().await?;
    Ok((answer.status(), answer.json().await.unwrap_or(Value::Null)))
}

async fn look(state: &AppState) -> anyhow::Result<()> {
    for (mut event, approval_id) in db::unknown_actions()? {
        let sent = DateTime::parse_from_rfc3339(&event.created_at)
            .map_or(DateTime::UNIX_EPOCH, |time| time.to_utc());
        let age = Utc::now() - sent;
        let known = match ask(state, &event).await {
            Ok((status, body)) => understand(status, body, age),
            Err(error) => {
                tracing::warn!(event_id = event.id, "could not ask how it ended: {error:#}");
                None
            }
        };
        if let Some((verdict, ending)) = known {
            event.status = verdict.status.into();
            event.error = verdict.reason;
            event.response_json = ending;
            if let Err(error) = settle(&event, &approval_id, "dispatch_reconciled") {
                tracing::error!(
                    event_id = event.id,
                    "could not save how it ended: {error:#}"
                );
            }
        } else if age > chrono::Duration::days(GIVE_UP_AFTER_DAYS) {
            db::stop_following(&event.id)?;
            let failed = verdict::never_known(&event);
            let evidence = json!({ "event": event });
            let what = "dispatch_never_known";
            db::settle_work_action(&approval_id, &event.id, failed, what, &evidence)?;
        }
    }
    Ok(())
}

pub(crate) fn start_background_loop() {
    tokio::spawn(async {
        let state = AppState::new();
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            if let Err(error) = look(&state).await {
                tracing::error!("could not settle an interrupted action: {error:#}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_answer_ends_the_waiting() {
        let minutes = chrono::Duration::minutes;
        let status = |status, body, age| {
            understand(status, body, age).map(|(verdict, answer)| (verdict.status, answer))
        };
        let ending = |status: &str| json!({ "run_id": "r1", "ending": { "status": status } });
        let ok = StatusCode::OK;
        assert_eq!(
            status(ok, ending("done"), minutes(1)).unwrap().0,
            "dispatched"
        );
        assert_eq!(
            status(ok, ending("interrupted"), minutes(1)).unwrap().0,
            "failed"
        );
        assert_eq!(status(ok, ending("uncertain"), minutes(1)), None);
        assert_eq!(status(ok, json!({ "ending": null }), minutes(999)), None);

        let unknown = json!({ "error": UNKNOWN_OPERATION });
        let missing = StatusCode::NOT_FOUND;
        assert_eq!(status(missing, unknown.clone(), minutes(1)), None);
        let (refused, answer) = status(missing, unknown, minutes(11)).unwrap();
        assert_eq!((refused, &answer["retry"]), ("refused", &json!(true)));
        // An older RepoReaper has no such page, which proves nothing.
        assert_eq!(status(missing, Value::Null, minutes(999)), None);
    }
}
