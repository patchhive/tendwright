//! The emergency stop as HiveCore keeps it: the order itself, what it found in flight, and which
//! products have confirmed it.
//!
//! The order is saved together with the suite pause, and a publication starts in a transaction
//! that reads it. So each publication either started before the stop and is listed with it, or it
//! does not start.

use patchhive_product_core::emergency_stop::{self, StopAnswer, StopOrder, StopState};
use patchhive_product_core::hivecore_kernel::PauseTarget;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::{
    connect, in_flight_for_pause_target_with_connection, insert_suite_event, json_string,
    load_pause_record, pause_target_in_transaction,
};
use crate::models::now_rfc3339;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS hive_core_emergency_stops (
  id TEXT PRIMARY KEY, reason TEXT NOT NULL, engaged_at TEXT NOT NULL,
  ended_at TEXT, publications_json TEXT NOT NULL
);
-- What each product last said about the newest order.
CREATE TABLE IF NOT EXISTS hive_core_emergency_stop_deliveries (
  product TEXT PRIMARY KEY,
  -- The revision that the product confirmed, or 0.
  revision INTEGER NOT NULL DEFAULT 0,
  answer_json TEXT, answered_at TEXT,
  problem TEXT NOT NULL DEFAULT '', asked_at TEXT NOT NULL
);";

/// A pull request slot that was taken when the stop began.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FoundPublication {
    pub reservation_id: String,
    /// It had already begun to write to GitHub. Otherwise it only held a slot.
    pub started: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopRecord {
    pub id: String,
    pub reason: String,
    pub engaged_at: String,
    pub ended_at: Option<String>,
    pub publications: Vec<FoundPublication>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopDelivery {
    pub revision: i64,
    pub answer: Option<StopAnswer>,
    pub answered_at: Option<String>,
    /// Why the product did not answer the last time. Empty when it did.
    pub problem: String,
    pub asked_at: String,
}

pub fn emergency_stop_order() -> rusqlite::Result<Option<StopOrder>> {
    emergency_stop::read(&*connect()?)
}

/// Begin an emergency stop, or return the one that is on.
pub fn engage_emergency_stop(reason: &str) -> rusqlite::Result<StopOrder> {
    engage(&mut *connect()?, reason)
}

pub(super) fn engage(conn: &mut Connection, reason: &str) -> rusqlite::Result<StopOrder> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let last = emergency_stop::read(&tx)?;
    if let Some(order) = last.clone().filter(StopOrder::is_on) {
        return Ok(order);
    }
    let now = now_rfc3339();
    let order = StopOrder {
        id: format!("stop_{}", uuid::Uuid::now_v7()),
        state: StopState::On,
        reason: reason.into(),
        engaged_at: now.clone(),
        revision: next_revision(last.as_ref()),
    };
    emergency_stop::save(&tx, &order)?;
    let publications = tx
        .prepare(
            "SELECT id, status = 'publishing' FROM pr_budget_reservations
             WHERE status IN ('reserved', 'publishing') ORDER BY created_at",
        )?
        .query_map([], |row| {
            Ok(FoundPublication {
                reservation_id: row.get(0)?,
                started: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    tx.execute(
        "INSERT INTO hive_core_emergency_stops (id, reason, engaged_at, publications_json)
         VALUES (?1, ?2, ?3, ?4)",
        params![order.id, reason, now, json_string(&publications)?],
    )?;
    tx.execute("DELETE FROM hive_core_emergency_stop_deliveries", [])?;
    // The pause is what refuses new dispatches. One that is there keeps its own reason.
    let paused = load_pause_record(&tx, &PauseTarget::Suite)?
        .is_some_and(|record| record.lifecycle.blocks_new_work());
    if !paused {
        let in_flight = in_flight_for_pause_target_with_connection(&tx, &PauseTarget::Suite)?;
        let reason = format!("Emergency stop: {reason}");
        pause_target_in_transaction(&tx, &PauseTarget::Suite, reason, in_flight)?;
    }
    let evidence = serde_json::json!({ "reason": reason, "publications": publications });
    insert_suite_event(&tx, "emergency_stop", &order.id, "engaged", &evidence, &now)?;
    tx.commit()?;
    Ok(order)
}

/// End exactly this stop. None if it is not the one that is on. The suite stays paused.
pub fn end_emergency_stop(id: &str) -> rusqlite::Result<Option<StopOrder>> {
    end(&mut *connect()?, id)
}

pub(super) fn end(conn: &mut Connection, id: &str) -> rusqlite::Result<Option<StopOrder>> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let Some(on) = emergency_stop::read(&tx)?.filter(|order| order.is_on() && order.id == id)
    else {
        return Ok(None);
    };
    let now = now_rfc3339();
    let order = StopOrder {
        state: StopState::Off,
        revision: next_revision(Some(&on)),
        ..on
    };
    emergency_stop::save(&tx, &order)?;
    tx.execute(
        "UPDATE hive_core_emergency_stops SET ended_at = ?2 WHERE id = ?1",
        params![id, now],
    )?;
    let evidence = serde_json::json!({ "suite_remains_paused": true });
    insert_suite_event(&tx, "emergency_stop", id, "ended", &evidence, &now)?;
    tx.commit()?;
    Ok(Some(order))
}

/// Later than every order that a product may have, also from before this database was made.
fn next_revision(last: Option<&StopOrder>) -> i64 {
    let now = chrono::Utc::now().timestamp_millis();
    last.map_or(now, |last| now.max(last.revision + 1))
}

pub(super) fn is_on(conn: &Connection) -> rusqlite::Result<bool> {
    Ok(emergency_stop::read(conn)?.is_some_and(|order| order.is_on()))
}

pub fn emergency_stop_record(id: &str) -> rusqlite::Result<Option<StopRecord>> {
    connect()?
        .query_row(
            "SELECT id, reason, engaged_at, ended_at, publications_json
             FROM hive_core_emergency_stops WHERE id = ?1",
            [id],
            |row| {
                Ok(StopRecord {
                    id: row.get(0)?,
                    reason: row.get(1)?,
                    engaged_at: row.get(2)?,
                    ended_at: row.get(3)?,
                    publications: from_json(4, &row.get::<_, String>(4)?)?,
                })
            },
        )
        .optional()
}

fn from_json<T: serde::de::DeserializeOwned>(column: usize, text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(text).map_err(|error| {
        let text = rusqlite::types::Type::Text;
        rusqlite::Error::FromSqlConversionFailure(column, text, Box::new(error))
    })
}

pub fn emergency_stop_delivery(product: &str) -> rusqlite::Result<Option<StopDelivery>> {
    connect()?
        .query_row(
            "SELECT revision, answer_json, answered_at, problem, asked_at
             FROM hive_core_emergency_stop_deliveries WHERE product = ?1",
            [product],
            |row| {
                let answer = row.get::<_, Option<String>>(1)?;
                Ok(StopDelivery {
                    revision: row.get(0)?,
                    answer: answer.map(|text| from_json(1, &text)).transpose()?,
                    answered_at: row.get(2)?,
                    problem: row.get(3)?,
                    asked_at: row.get(4)?,
                })
            },
        )
        .optional()
}

/// Save what a product said, or why it said nothing. What it said before is kept then.
pub fn record_emergency_stop_delivery(
    product: &str,
    answer: &Result<StopAnswer, String>,
) -> rusqlite::Result<()> {
    let now = now_rfc3339();
    let conn = connect()?;
    match answer {
        Ok(answer) => conn.execute(
            "INSERT INTO hive_core_emergency_stop_deliveries
               (product, revision, answer_json, answered_at, asked_at)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(product) DO UPDATE SET revision = excluded.revision,
               answer_json = excluded.answer_json, answered_at = excluded.answered_at,
               problem = '', asked_at = excluded.asked_at",
            params![product, answer.order.revision, json_string(answer)?, now],
        ),
        Err(problem) => conn.execute(
            "INSERT INTO hive_core_emergency_stop_deliveries (product, problem, asked_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(product) DO UPDATE SET problem = excluded.problem,
               asked_at = excluded.asked_at",
            params![product, problem, now],
        ),
    }?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use patchhive_product_core::hivecore_kernel::{DrainState, PauseLifecycle};

    use super::*;
    use crate::db::{
        begin_pr_reservation_publication_with_connection, init_schema, load_pause_records,
        resume_target_with_connection,
    };

    fn database() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        for (id, status) in [
            ("held", "reserved"),
            ("going", "publishing"),
            ("open", "committed"),
        ] {
            conn.execute(
                "INSERT INTO pr_budget_reservations
                 (id, product_slug, repository, run_id, action, status, created_at, expires_at, updated_at)
                 VALUES (?1, 'repo-reaper', 'acme/app', 'run', 'open', ?2, ?1, '2999-01-01T00:00:00Z', '1')",
                [id, status],
            )
            .unwrap();
        }
        conn
    }

    fn suite_pause(conn: &Connection) -> PauseLifecycle {
        let mut records = load_pause_records(conn).unwrap();
        records.retain(|record| record.target == PauseTarget::Suite);
        records.remove(0).lifecycle
    }

    #[test]
    fn no_publication_starts_during_a_stop() {
        let mut conn = database();
        let order = engage(&mut conn, "A leaked token").unwrap();
        assert_eq!(engage(&mut conn, "again").unwrap(), order, "one stop");
        let found: String = conn
            .query_row(
                "SELECT publications_json FROM hive_core_emergency_stops",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let found: Vec<FoundPublication> = serde_json::from_str(&found).unwrap();
        let found: Vec<_> = found
            .iter()
            .map(|found| (found.reservation_id.as_str(), found.started))
            .collect();
        assert_eq!(found, [("going", true), ("held", false)]);

        let begin = |conn: &mut Connection| {
            begin_pr_reservation_publication_with_connection(conn, "held", "2")
                .unwrap()
                .unwrap()
                .lifecycle
        };
        assert!(begin(&mut conn).is_reserved());
        assert!(end(&mut conn, "another").unwrap().is_none());
        assert!(begin(&mut conn).is_reserved());
        let off = end(&mut conn, &order.id).unwrap().unwrap();
        assert!(!off.is_on() && off.revision > order.revision);
        assert!(begin(&mut conn).is_publishing());
    }

    #[test]
    fn the_suite_stays_paused_until_someone_resumes_it() {
        let mut conn = database();
        let order = engage(&mut conn, "A leaked token").unwrap();
        assert!(matches!(
            suite_pause(&conn),
            PauseLifecycle::Paused { reason, drain: DrainState::Drained { .. }, .. }
                if reason == "Emergency stop: A leaked token"
        ));
        let resume = |conn: &mut Connection| {
            resume_target_with_connection(conn, PauseTarget::Suite)
                .unwrap()
                .lifecycle
                .blocks_new_work()
        };
        assert!(resume(&mut conn), "not during the stop");
        end(&mut conn, &order.id).unwrap().unwrap();
        assert!(suite_pause(&conn).blocks_new_work());
        assert!(!resume(&mut conn));
    }

    #[test]
    fn an_earlier_pause_keeps_its_reason() {
        let mut conn = database();
        let tx = conn.transaction().unwrap();
        pause_target_in_transaction(&tx, &PauseTarget::Suite, "Holidays".into(), 0).unwrap();
        tx.commit().unwrap();
        engage(&mut conn, "A leaked token").unwrap();
        assert!(matches!(
            suite_pause(&conn),
            PauseLifecycle::Paused { reason, .. } if reason == "Holidays"
        ));
    }
}
