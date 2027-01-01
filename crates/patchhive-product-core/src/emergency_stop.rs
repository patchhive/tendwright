//! The suite's emergency stop. HiveCore orders it, and every product that can write to GitHub
//! obeys it.
//!
//! The order is saved in the product's database, so a restart does not end it. Inside Tendwright
//! that is the same row for everyone. A product that runs without HiveCore never gets an order,
//! so nothing changes for it.
//!
//! Stopping is a request to work that is under way. What the order guarantees is that nothing new
//! is written to GitHub once a product has it: each write asks [`refusal`] right before it.

use std::{
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        PoisonError, RwLock,
    },
};

use anyhow::{Context, Result};
use axum::{
    http::StatusCode,
    routing::{post, MethodRouter},
    Json,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Where a product takes the order, below its own address.
pub const PATH: &str = "/emergency-stop";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StopState {
    On,
    Off,
}

/// The newest order. One with a lower revision is late, and is ignored.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StopOrder {
    pub id: String,
    pub state: StopState,
    pub reason: String,
    /// When the stop began, also once it is over.
    pub engaged_at: String,
    pub revision: i64,
}

impl StopOrder {
    pub fn is_on(&self) -> bool {
        self.state == StopState::On
    }
}

/// What became of one piece of work that the stop found.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OperationState {
    /// It was asked to stop, and does so before its next step.
    Stopping,
    /// It was cancelled.
    Cancelled,
    /// It ended by itself before it could be cancelled.
    Ended,
    /// The product cannot cancel it. It writes nothing to GitHub anymore.
    CannotCancel,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoppedOperation {
    /// Missing for work that has no record of its own, or none yet.
    pub run_id: Option<String>,
    /// `hunt`, `dry_run`, `follow_up` or `job`.
    pub kind: String,
    pub repository: Option<String>,
    pub started_at: Option<String>,
    pub state: OperationState,
}

/// A product's reply to an order.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StopAnswer {
    /// The order that holds in the product now.
    pub order: StopOrder,
    /// Empty once the stop is over.
    pub operations: Vec<StoppedOperation>,
}

static CURRENT: RwLock<Option<StopOrder>> = RwLock::new(None);
static STOPS: AtomicU64 = AtomicU64::new(0);

/// The order that holds in this process.
pub fn current() -> Option<StopOrder> {
    CURRENT
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Why nothing may be started or written now, or None when it may.
pub fn refusal() -> Option<String> {
    current().filter(StopOrder::is_on).map(|order| {
        format!(
            "The emergency stop is on, so nothing new starts and nothing is written to GitHub. It can be ended in HiveCore. Reason: {}",
            order.reason
        )
    })
}

/// [`refusal`] as an error, for a write that is about to happen.
pub fn check() -> Result<()> {
    refusal().map_or(Ok(()), |reason| Err(anyhow::anyhow!(reason)))
}

/// Taken when work starts. It knows of every stop since then, also one that is already over.
#[derive(Debug, Clone, Copy)]
pub struct Started(u64);

impl Started {
    pub fn now() -> Self {
        Self(STOPS.load(Ordering::SeqCst))
    }

    pub fn stopped_since(self) -> bool {
        refusal().is_some() || STOPS.load(Ordering::SeqCst) != self.0
    }
}

/// Let an order hold in this process. Returns false for one that is late.
pub fn apply(order: &StopOrder) -> bool {
    let mut current = CURRENT.write().unwrap_or_else(PoisonError::into_inner);
    if current
        .as_ref()
        .is_some_and(|now| now.revision >= order.revision)
    {
        return false;
    }
    if order.is_on() {
        STOPS.fetch_add(1, Ordering::SeqCst);
    }
    *current = Some(order.clone());
    true
}

pub fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS patchhive_emergency_stop (
           singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
           id TEXT NOT NULL, state TEXT NOT NULL, reason TEXT NOT NULL,
           engaged_at TEXT NOT NULL, revision INTEGER NOT NULL
         );",
    )
}

/// The saved order. A state that nobody knows counts as a stop.
pub fn read(conn: &Connection) -> rusqlite::Result<Option<StopOrder>> {
    conn.query_row(
        "SELECT id, state, reason, engaged_at, revision FROM patchhive_emergency_stop",
        [],
        |row| {
            let off = row.get::<_, String>(1)? == "off";
            Ok(StopOrder {
                id: row.get(0)?,
                state: if off { StopState::Off } else { StopState::On },
                reason: row.get(2)?,
                engaged_at: row.get(3)?,
                revision: row.get(4)?,
            })
        },
    )
    .optional()
}

/// Save an order, unless a newer one is there.
pub fn save(conn: &Connection, order: &StopOrder) -> rusqlite::Result<()> {
    let state = if order.is_on() { "on" } else { "off" };
    conn.execute(
        "INSERT INTO patchhive_emergency_stop (singleton, id, state, reason, engaged_at, revision)
         VALUES (1, ?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(singleton) DO UPDATE SET id=excluded.id, state=excluded.state,
           reason=excluded.reason, engaged_at=excluded.engaged_at, revision=excluded.revision
         WHERE excluded.revision > revision",
        params![
            order.id,
            state,
            order.reason,
            order.engaged_at,
            order.revision
        ],
    )?;
    Ok(())
}

fn open(db_path: &Path) -> Result<Connection> {
    let conn = crate::sqlite::open_private(db_path)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(conn)
}

/// At startup, before any work: let the order hold that was saved before.
pub fn restore(db_path: &Path) -> Result<()> {
    let order = open(db_path)
        .and_then(|conn| {
            init_schema(&conn)?;
            Ok(read(&conn)?)
        })
        .context("could not read whether the emergency stop is on")?;
    if let Some(order) = order {
        if order.is_on() {
            tracing::warn!(reason = order.reason, "the emergency stop is on");
        }
        apply(&order);
    }
    Ok(())
}

/// Obey an order, and keep it. A stop holds at once, even if it cannot be saved. Its end holds
/// only once it is saved.
pub fn receive(db_path: &Path, order: &StopOrder) -> Result<StopOrder> {
    if order.is_on() {
        apply(order);
    }
    let conn = open(db_path)?;
    init_schema(&conn)?;
    save(&conn, order)?;
    apply(order);
    Ok(current().unwrap_or_else(|| order.clone()))
}

/// The jobs of a product that cannot cancel any.
pub fn running_jobs(product: &str) -> Vec<StoppedOperation> {
    crate::activity::current()
        .into_iter()
        .filter(|job| job.product == product)
        .map(|job| StoppedOperation {
            run_id: None,
            kind: "job".into(),
            repository: job.repository,
            started_at: Some(job.started_at),
            state: OperationState::CannotCancel,
        })
        .collect()
}

pub fn could_not_save(error: &anyhow::Error) -> (StatusCode, Json<Value>) {
    tracing::error!("could not save the emergency stop: {error:#}");
    let error = format!("Could not save the order: {error:#}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": error })),
    )
}

/// `POST /emergency-stop` of a product that cannot cancel its jobs.
pub fn route<S>(product: &'static str, db_path: String) -> MethodRouter<S>
where
    S: Clone + Send + Sync + 'static,
{
    post(move |Json(order): Json<StopOrder>| async move {
        let order = receive(db_path.as_ref(), &order).map_err(|error| could_not_save(&error))?;
        let operations = if order.is_on() {
            running_jobs(product)
        } else {
            Vec::new()
        };
        Ok::<_, (StatusCode, Json<Value>)>(Json(StopAnswer { order, operations }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(state: StopState, revision: i64) -> StopOrder {
        StopOrder {
            id: format!("stop_{revision}"),
            state,
            reason: "A leaked token".into(),
            engaged_at: "2027-01-01T00:00:00Z".into(),
            revision,
        }
    }

    /// One test, because the order holds for the whole process.
    #[test]
    fn the_newest_order_holds_and_survives_a_restart() {
        let path = std::env::temp_dir().join(format!("stop-{}.db", uuid::Uuid::new_v4()));
        restore(&path).unwrap();
        assert_eq!(refusal(), None, "nobody ordered anything");
        let before = Started::now();
        assert!(!before.stopped_since());

        receive(&path, &order(StopState::On, 2)).unwrap();
        assert!(refusal().unwrap().contains("A leaked token"));
        assert!(check().is_err() && before.stopped_since());
        // A late end of an earlier stop.
        receive(&path, &order(StopState::Off, 1)).unwrap();
        assert!(refusal().is_some());
        assert_eq!(read(&open(&path).unwrap()).unwrap().unwrap().revision, 2);

        *CURRENT.write().unwrap() = None;
        restore(&path).unwrap();
        assert!(refusal().is_some(), "a restart does not end it");

        receive(&path, &order(StopState::Off, 3)).unwrap();
        assert!(check().is_ok());
        assert!(before.stopped_since(), "work from before stays stopped");
        assert!(!Started::now().stopped_since());

        // A stop that cannot be saved holds all the same.
        assert!(receive("/nowhere/at/all.db".as_ref(), &order(StopState::On, 4)).is_err());
        assert!(refusal().is_some());
        assert!(receive("/nowhere/at/all.db".as_ref(), &order(StopState::Off, 5)).is_err());
        assert!(refusal().is_some(), "an end that cannot be saved does not");

        let conn = open(&path).unwrap();
        conn.execute("UPDATE patchhive_emergency_stop SET state='?'", [])
            .unwrap();
        assert!(read(&conn).unwrap().unwrap().is_on(), "unknown is a stop");
        std::fs::remove_file(path).unwrap();
    }
}
