//! Every action is saved before it is sent. Whatever happens after that, HiveCore knows that
//! it asked, and can ask the product later how it ended.

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use super::{
    add_missing_column, connect, insert_suite_event, json_string, load_work_item_by_id,
    load_work_items_by_state, ACTION_EVENT_COLUMNS,
};
use crate::{
    conductor::{WorkItem, WorkLifecycle},
    models::ProductActionEvent,
    verdict,
};

pub(super) fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    let table = "product_action_events";
    add_missing_column(conn, table, "approval_id", "TEXT NOT NULL DEFAULT ''")?;
    // 1 while the product can still be asked how it ended.
    add_missing_column(conn, table, "follow", "INTEGER NOT NULL DEFAULT 0")
}

/// Save an action that is about to be sent.
pub fn record_action_intent(
    event: &ProductActionEvent,
    approval_id: Option<&str>,
) -> rusqlite::Result<()> {
    record_intent(&*connect()?, event, approval_id)
}

pub(super) fn record_intent(
    conn: &Connection,
    event: &ProductActionEvent,
    approval_id: Option<&str>,
) -> rusqlite::Result<()> {
    super::write_action_event(conn, event)?;
    conn.execute(
        "UPDATE product_action_events SET approval_id=?1, follow=?2 WHERE id=?3",
        params![
            approval_id.unwrap_or_default(),
            verdict::can_be_asked(&event.product_slug),
            event.id
        ],
    )?;
    Ok(())
}

/// Actions and their approvals, newest last. An action without an approval has an empty one.
fn select(conn: &Connection, filter: &str) -> rusqlite::Result<Vec<(ProductActionEvent, String)>> {
    let sql = format!(
        "SELECT {ACTION_EVENT_COLUMNS}, approval_id FROM product_action_events
         WHERE {filter} ORDER BY created_at LIMIT 100"
    );
    let mut rows = conn.prepare(&sql)?;
    let rows = rows.query_map([], |row| {
        Ok((super::action_event_from_row(row)?, row.get(13)?))
    })?;
    rows.collect()
}

/// Actions that were on their way when HiveCore stopped.
pub fn interrupted_actions() -> rusqlite::Result<Vec<(ProductActionEvent, String)>> {
    select(&*connect()?, "status='dispatching'")
}

/// Actions whose end is unknown, although the product can say it.
pub fn unknown_actions() -> rusqlite::Result<Vec<(ProductActionEvent, String)>> {
    select(&*connect()?, "status='uncertain' AND follow=1")
}

/// Nobody will ask about it anymore.
pub fn stop_following(event_id: &str) -> rusqlite::Result<()> {
    connect()?.execute(
        "UPDATE product_action_events SET follow=0 WHERE id=?1",
        [event_id],
    )?;
    Ok(())
}

/// Work that waits for an approval, with the id of that approval.
pub fn work_awaiting_approval() -> rusqlite::Result<Vec<(WorkItem, String)>> {
    let items = load_work_items_by_state(&*connect()?, &["awaiting_approval"])?;
    let approval = |item: &WorkItem| match &item.lifecycle {
        WorkLifecycle::AwaitingApproval { approval_id, .. } => Some(approval_id.clone()),
        _ => None,
    };
    let items = items.into_iter();
    Ok(items
        .filter_map(|item| approval(&item).map(|approval| (item, approval)))
        .collect())
}

/// Move the work that waits for this approval, or for the end of this action.
pub fn settle_work_action(
    approval_id: &str,
    event_id: &str,
    lifecycle: WorkLifecycle,
    event: &str,
    evidence: &serde_json::Value,
) -> rusqlite::Result<Option<WorkItem>> {
    settle_work(
        &mut *connect()?,
        approval_id,
        event_id,
        lifecycle,
        event,
        evidence,
    )
}

pub(super) fn settle_work(
    conn: &mut Connection,
    approval_id: &str,
    event_id: &str,
    lifecycle: WorkLifecycle,
    event: &str,
    evidence: &serde_json::Value,
) -> rusqlite::Result<Option<WorkItem>> {
    let transaction = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let waiting = load_work_items_by_state(&transaction, &["awaiting_approval", "dispatched"])?;
    let Some(item) = waiting.into_iter().find(|item| match &item.lifecycle {
        WorkLifecycle::AwaitingApproval {
            approval_id: id, ..
        } => id == approval_id,
        WorkLifecycle::Dispatched {
            action_event_id: id,
            receiving_run_id: None,
            ..
        } => id == event_id,
        _ => false,
    }) else {
        transaction.commit()?;
        return Ok(None);
    };
    let now = crate::models::now_rfc3339();
    transaction.execute(
        "UPDATE hive_core_work_items SET state_kind = ?1, state_json = ?2, updated_at = ?3
         WHERE id = ?4",
        params![lifecycle.kind(), json_string(&lifecycle)?, now, item.id],
    )?;
    transaction.execute(
        "INSERT INTO hive_core_work_item_events
         (work_item_id, event, evidence_json, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![item.id, event, json_string(evidence)?, now],
    )?;
    insert_suite_event(&transaction, "work_item", &item.id, event, evidence, &now)?;
    let updated = load_work_item_by_id(&transaction, &item.id)?;
    transaction.commit()?;
    Ok(updated)
}

/// Settle the budget and the sandbox that a crash left reserved for this work, if any.
pub fn charge_abandoned_work(
    work_item_id: &str,
    cents: impl Fn(u64) -> Option<u64>,
    reason: &str,
) -> rusqlite::Result<()> {
    let sql = "SELECT ai.id, COALESCE(sandbox.id, ''), ai.reserved_cents FROM hive_core_ai_budget_reservations ai
         LEFT JOIN hive_core_sandbox_leases sandbox ON sandbox.work_item_id = ai.work_item_id
         WHERE ai.work_item_id = ?1 AND ai.state_kind IN ('reserved', 'expired')
         ORDER BY ai.created_at DESC";
    let mut conn = connect()?;
    let found = conn
        .query_row(sql, [work_item_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, u32>(2)?,
            ))
        })
        .optional()?;
    let Some((ai, sandbox, reserved)) = found else {
        return Ok(());
    };
    super::settle_resources(&mut conn, &ai, &sandbox, cents(u64::from(reserved)), reason)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(id: &str, product: &str, status: &str) -> ProductActionEvent {
        serde_json::from_value(json!({
            "id": id, "product_slug": product, "action_id": "run", "action_label": "",
            "method": "POST", "path": "/run", "target_url": "", "status": status,
            "remote_status": null, "request_json": null, "response_json": null, "error": "",
            "created_at": id,
        }))
        .unwrap()
    }

    #[test]
    fn an_action_is_followed_until_its_end_is_known() {
        let conn = Connection::open_in_memory().unwrap();
        super::super::init_schema(&conn).unwrap();
        for product in ["repo-reaper", "signal-hive"] {
            record_intent(&conn, &event(product, product, "dispatching"), Some("apr")).unwrap();
        }
        let sending = select(&conn, "status='dispatching'").unwrap();
        assert_eq!(sending.len(), 2);
        assert_eq!(sending[0].1, "apr");

        // The same row changes. Only RepoReaper can be asked later.
        for product in ["repo-reaper", "signal-hive"] {
            let after = event(product, product, "uncertain");
            super::super::write_action_event(&conn, &after).unwrap();
        }
        assert!(select(&conn, "status='dispatching'").unwrap().is_empty());
        let open = select(&conn, "status='uncertain' AND follow=1").unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].0.id, "repo-reaper");
    }
}
