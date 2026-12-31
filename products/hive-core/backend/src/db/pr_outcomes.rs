//! What became of a pull request. The slot, the outcome, the work and the task to pass the
//! lesson on are saved together, so that no crash can leave one without the others.

use patchhive_product_core::hivecore_kernel::WorkOutcomeKind;
use rusqlite::{params, Connection, Transaction, TransactionBehavior};

use super::{
    connect, insert_suite_event, load_pr_reservation, record_outcome, record_pr_budget_event,
};
use crate::models::PrBudgetReservation;

pub const MERGED: &str = "GitHub reconciliation observed the pull request was merged.";
pub const CLOSED: &str = "GitHub reconciliation observed the pull request was closed.";
/// After this many failures, a lesson is no longer sent.
const MAX_FEEDBACK_TRIES: u32 = 20;

fn reason(outcome: WorkOutcomeKind) -> &'static str {
    match outcome {
        WorkOutcomeKind::Merged => MERGED,
        _ => CLOSED,
    }
}

/// Free the slot of exactly this pull request, and record its outcome. Returns false if
/// someone else did it already.
pub fn close_pull_request(
    reservation_id: &str,
    pr_url: &str,
    outcome: WorkOutcomeKind,
    at: &str,
) -> rusqlite::Result<bool> {
    close(&mut *connect()?, reservation_id, pr_url, outcome, at)
}

pub(super) fn close(
    conn: &mut Connection,
    reservation_id: &str,
    pr_url: &str,
    outcome: WorkOutcomeKind,
    at: &str,
) -> rusqlite::Result<bool> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let changed = tx.execute(
        "UPDATE pr_budget_reservations SET status = 'released', reason = ?3, updated_at = ?4
         WHERE id = ?1 AND status = 'committed' AND pr_url = ?2",
        params![reservation_id, pr_url, reason(outcome), at],
    )?;
    if changed == 0 {
        return Ok(false);
    }
    let reservation =
        load_pr_reservation(&tx, reservation_id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
    record_pr_budget_event(&tx, &reservation, "reconciled_release", reason(outcome), at)?;
    record(&tx, &reservation, pr_url, outcome, at)?;
    tx.commit()?;
    Ok(true)
}

fn record(
    tx: &Transaction<'_>,
    reservation: &PrBudgetReservation,
    pr_url: &str,
    outcome: WorkOutcomeKind,
    at: &str,
) -> rusqlite::Result<()> {
    let work = record_outcome(tx, reservation, pr_url, outcome, reason(outcome), at)?;
    if let (Some(work), WorkOutcomeKind::ClosedUnmerged) = (work, outcome) {
        let lesson = serde_json::json!({ "repository": reservation.repository, "pr_url": pr_url });
        insert_suite_event(
            tx,
            "work_item",
            &work.id,
            "failguard_feedback_pending",
            &lesson,
            at,
        )?;
    }
    Ok(())
}

/// Slots that were freed without an outcome, before both were saved together. Only a reason
/// that says what GitHub showed counts as evidence. Returns how many outcomes were added.
pub fn backfill_outcomes(at: &str) -> rusqlite::Result<usize> {
    backfill(&mut *connect()?, at)
}

pub(super) fn backfill(conn: &mut Connection, at: &str) -> rusqlite::Result<usize> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rows: Vec<(String, String, String)> = tx
        .prepare(
            "SELECT id, pr_url, reason FROM pr_budget_reservations AS slot
             WHERE status = 'released' AND pr_url <> '' AND NOT EXISTS
               (SELECT 1 FROM hive_core_work_outcomes WHERE pr_url = slot.pr_url)",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut added = 0;
    for (id, pr_url, reason) in rows {
        // RepoReaper used to free the slots of a whole run, so its reason must name this one.
        let number = pr_url.rsplit('/').next().unwrap_or_default();
        let observed =
            |state| reason == format!("RepoReaper observed pull request #{number} as {state}.");
        let outcome = if reason == MERGED || observed("merged") {
            WorkOutcomeKind::Merged
        } else if reason == CLOSED || observed("closed") {
            WorkOutcomeKind::ClosedUnmerged
        } else {
            continue;
        };
        if let Some(reservation) = load_pr_reservation(&tx, &id)? {
            record(&tx, &reservation, &pr_url, outcome, at)?;
            added += 1;
        }
    }
    tx.commit()?;
    Ok(added)
}

/// Lessons that still have to reach FailGuard: the work item, and what is known about it.
pub fn pending_feedback() -> rusqlite::Result<Vec<(String, serde_json::Value)>> {
    pending(&*connect()?)
}

pub(super) fn pending(conn: &Connection) -> rusqlite::Result<Vec<(String, serde_json::Value)>> {
    let mut rows = conn.prepare(
        "SELECT entity_id, evidence_json FROM hive_core_suite_events AS task
         WHERE event_kind = 'failguard_feedback_pending'
           AND NOT EXISTS (SELECT 1 FROM hive_core_suite_events WHERE entity_id = task.entity_id
             AND event_kind IN ('failguard_feedback_submitted', 'failguard_feedback_not_configured'))
           AND (SELECT COUNT(*) FROM hive_core_suite_events WHERE entity_id = task.entity_id
             AND event_kind = 'failguard_feedback_failed') < ?1
         ORDER BY created_at LIMIT 20",
    )?;
    let rows = rows.query_map([MAX_FEEDBACK_TRIES], |row| {
        Ok((row.get(0)?, super::raw_json(row.get(1)?)))
    })?;
    rows.collect()
}
