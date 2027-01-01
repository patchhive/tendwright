//! The one operation that may go on at a time, and the ways to follow it and to stop it.
//!
//! Stopping is a request. Work looks for it between its steps, so a pull request that is being
//! opened is still opened and recorded, and an AI call that was already paid for is not lost.
//!
//! Everything that a run tells the page is kept until it ends. A page that opens later, or that
//! did not start the run, gets all of it and then the rest as it happens.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    Json,
};
use serde_json::{json, Value};
use std::convert::Infallible;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, MutexGuard, PoisonError,
};

use patchhive_product_core::emergency_stop::{
    self, OperationState, StopAnswer, StopOrder, StoppedOperation,
};
use rusqlite::params;
use tokio::sync::{mpsc, watch};

use crate::{fix_worker::Tx, pipeline::persist_run_phase, state::AppState};

/// What the page and HiveCore are told when a person stopped a run.
pub const STOPPED: &str = "A person stopped this run.";

struct Operation {
    /// Unknown until the run is saved, and only then can it be stopped.
    run_id: Option<String>,
    dry_run: bool,
    /// Ends the work early. The cost budget sets it too.
    cancel: Arc<AtomicBool>,
    stopped_by_person: bool,
    /// What the run has told the page so far. It closes when the run ends.
    told: watch::Receiver<Vec<Event>>,
}

#[derive(Default)]
pub struct ActiveRun(Mutex<Option<Operation>>);

impl ActiveRun {
    fn lock(&self) -> MutexGuard<'_, Option<Operation>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_active(&self) -> bool {
        self.lock().is_some()
    }

    /// The saved run that is going on, or null.
    pub fn describe(&self) -> Value {
        let operation = self.lock();
        let Some((operation, run_id)) = operation
            .as_ref()
            .and_then(|operation| Some((operation, operation.run_id.as_ref()?)))
        else {
            return Value::Null;
        };
        json!({
            "run_id": run_id,
            "dry_run": operation.dry_run,
            "stopping": operation.stopped_by_person,
        })
    }

    fn told(&self, run_id: &str) -> Option<watch::Receiver<Vec<Event>>> {
        let operation = self.lock();
        let operation = operation.as_ref()?;
        (operation.run_id.as_deref() == Some(run_id)).then(|| operation.told.clone())
    }

    /// Ask the run to stop. None if it is not the one going on, or else whether this is the
    /// first time that someone asks.
    pub fn stop(&self, run_id: &str) -> Option<bool> {
        let mut operation = self.lock();
        let operation = operation
            .as_mut()
            .filter(|operation| operation.run_id.as_deref() == Some(run_id))?;
        operation.cancel.store(true, Ordering::SeqCst);
        Some(!std::mem::replace(&mut operation.stopped_by_person, true))
    }

    /// Ask whatever goes on to stop, also a run that is not saved yet. Returns its id if it has
    /// one, unless someone asked before.
    fn stop_any(&self) -> Option<String> {
        let mut operation = self.lock();
        let operation = operation.as_mut()?;
        operation.cancel.store(true, Ordering::SeqCst);
        let first = !std::mem::replace(&mut operation.stopped_by_person, true);
        operation.run_id.clone().filter(|_| first)
    }

    /// Something holds the place, but its run is not saved yet.
    fn is_starting(&self) -> bool {
        self.lock()
            .as_ref()
            .is_some_and(|operation| operation.run_id.is_none())
    }
}

/// Holds the place of the one operation until it is dropped.
pub struct ActiveRunGuard {
    active: Arc<ActiveRun>,
    /// Shared with the work, which ends early once it is true.
    pub cancel: Arc<AtomicBool>,
}

impl ActiveRunGuard {
    pub fn claim(active: Arc<ActiveRun>) -> Result<Self, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut operation = active.lock();
        if operation.is_some() {
            return Err("A RepoReaper operation is already active".into());
        }
        // Asked while the place is locked. A stop that comes later finds this operation there.
        if let Some(reason) = emergency_stop::refusal() {
            return Err(reason);
        }
        *operation = Some(Operation {
            run_id: None,
            dry_run: false,
            cancel: cancel.clone(),
            stopped_by_person: false,
            told: watch::channel(Vec::new()).1,
        });
        drop(operation);
        Ok(Self { active, cancel })
    }

    /// The run is saved under this id, so it can be stopped from now on.
    pub fn started(&self, run_id: &str, dry_run: bool) {
        if let Some(operation) = self.active.lock().as_mut() {
            operation.run_id = Some(run_id.into());
            operation.dry_run = dry_run;
        }
    }

    /// Keep what the run tells `page`, for other pages. The run must use the sender that this
    /// returns. A page that is gone does not hold the run up.
    pub fn keep(&self, page: Tx) -> Tx {
        let (tx, mut rx) = mpsc::channel(256);
        let (told, reader) = watch::channel(Vec::new());
        if let Some(operation) = self.active.lock().as_mut() {
            operation.told = reader;
        }
        tokio::spawn(async move {
            while let Some(Ok(event)) = rx.recv().await {
                let event: Event = event;
                told.send_modify(|all| all.push(event.clone()));
                let _ = page.send(Ok(event)).await;
            }
        });
        tx
    }

    pub fn stopped_by_person(&self) -> bool {
        self.active
            .lock()
            .as_ref()
            .is_some_and(|operation| operation.stopped_by_person)
    }
}

impl Drop for ActiveRunGuard {
    fn drop(&mut self) {
        *self.active.lock() = None;
    }
}

/// `GET /runs/{run_id}/live`: the events of the run that is going on, from its start.
pub async fn follow_run(State(state): State<AppState>, Path(run_id): Path<String>) -> Response {
    let Some(told) = state.active_run.told(&run_id) else {
        let error = format!("Run {run_id} is not going on. Its record is in the history.");
        return (StatusCode::NOT_FOUND, Json(json!({ "error": error }))).into_response();
    };
    let events = futures::stream::unfold((told, 0), |(mut told, sent)| async move {
        loop {
            let next = told.borrow_and_update().get(sent).cloned();
            if let Some(event) = next {
                return Some((Ok::<_, Infallible>(event), (told, sent + 1)));
            }
            told.changed().await.ok()?;
        }
    });
    Sse::new(events)
        .keep_alive(KeepAlive::default())
        .into_response()
}

/// `POST /runs/{run_id}/stop`. The id is there so that an old page can't stop a newer run.
pub async fn stop_run(
    State(state): State<AppState>,
    Path(run_id): Path<String>,
) -> (StatusCode, Json<Value>) {
    let Some(first) = state.active_run.stop(&run_id) else {
        let error = format!("Run {run_id} is not going on, so there is nothing to stop.");
        return (StatusCode::CONFLICT, Json(json!({ "error": error })));
    };
    if first {
        tracing::info!(run_id, "a person asked to stop the run");
        persist_run_phase(&run_id, "stop", "A person asked RepoReaper to stop.");
    }
    (
        StatusCode::ACCEPTED,
        Json(json!({ "run_id": run_id, "stopping": true })),
    )
}

/// `POST /emergency-stop`: HiveCore's order to stop everything, or its end.
pub async fn emergency_stop(
    State(state): State<AppState>,
    Json(order): Json<StopOrder>,
) -> Result<Json<StopAnswer>, (StatusCode, Json<Value>)> {
    let received = emergency_stop::receive(crate::db::db_path().as_ref(), &order);
    // Cancel first. Whether the order could be saved matters less.
    if emergency_stop::refusal().is_some() {
        if let Some(run_id) = state.active_run.stop_any() {
            tracing::info!(run_id, "the emergency stop asked the run to stop");
            persist_run_phase(
                &run_id,
                "stop",
                "HiveCore's emergency stop reached this run.",
            );
        }
    }
    let order = received.map_err(|error| emergency_stop::could_not_save(&error))?;
    let operations = if order.is_on() {
        stopped_operations(&state.active_run, &order.engaged_at)
            .await
            .map_err(|error| emergency_stop::could_not_save(&error))?
    } else {
        Vec::new()
    };
    Ok(Json(StopAnswer { order, operations }))
}

/// Every run that was going on when the stop began, or that it found later.
async fn stopped_operations(
    active: &ActiveRun,
    since: &str,
) -> anyhow::Result<Vec<StoppedOperation>> {
    let starting = active.is_starting();
    let conn = crate::db::wait_for_conn().await?;
    let mut runs = conn.prepare(
        "SELECT id, config_json, dry_run, started_at, status, finished_at IS NOT NULL
         FROM repo_reaper_runs
         WHERE finished_at IS NULL AND status='running' OR finished_at >= ?1
         ORDER BY started_at",
    )?;
    let mut operations = runs
        .query_map(params![since], |row| {
            let config: String = row.get::<_, Option<String>>(1)?.unwrap_or_default();
            let config: Value = serde_json::from_str(&config).unwrap_or_default();
            let (status, ended) = (row.get::<_, String>(4)?, row.get::<_, bool>(5)?);
            let kind = if config["kind"] == "pr_follow_up" {
                "follow_up"
            } else if row.get::<_, bool>(2)? {
                "dry_run"
            } else {
                "hunt"
            };
            let repository = ["repo", "target_repo"]
                .iter()
                .find_map(|key| config[key].as_str().filter(|name| !name.is_empty()));
            Ok(StoppedOperation {
                run_id: Some(row.get(0)?),
                kind: kind.into(),
                repository: repository.map(str::to_owned),
                started_at: row.get(3)?,
                state: match status.as_str() {
                    _ if !ended => OperationState::Stopping,
                    "cancelled" => OperationState::Cancelled,
                    _ => OperationState::Ended,
                },
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if starting {
        operations.push(StoppedOperation {
            run_id: None,
            kind: "hunt".into(),
            repository: None,
            started_at: None,
            state: OperationState::Stopping,
        });
    }
    Ok(operations)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_operation_at_a_time() {
        let active = Arc::new(ActiveRun::default());
        let guard = ActiveRunGuard::claim(active.clone()).expect("first operation");
        assert!(active.is_active());
        assert!(ActiveRunGuard::claim(active.clone()).is_err());
        drop(guard);
        assert!(!active.is_active());
        assert!(ActiveRunGuard::claim(active).is_ok());
    }

    #[test]
    fn a_stop_reaches_only_the_run_it_names() {
        let active = Arc::new(ActiveRun::default());
        assert_eq!(active.stop("one"), None);

        let first = ActiveRunGuard::claim(active.clone()).expect("first operation");
        assert_eq!(active.describe(), Value::Null);
        first.started("one", true);
        assert_eq!(active.stop("another"), None);
        assert!(!first.cancel.load(Ordering::SeqCst));
        assert_eq!(active.stop("one"), Some(true));
        assert_eq!(active.stop("one"), Some(false));
        assert!(first.cancel.load(Ordering::SeqCst) && first.stopped_by_person());
        assert_eq!(
            active.describe(),
            json!({ "run_id": "one", "dry_run": true, "stopping": true })
        );
        drop(first);

        let next = ActiveRunGuard::claim(active.clone()).expect("next operation");
        next.started("two", false);
        assert_eq!(active.stop("one"), None, "the next run goes on");
        assert!(!next.cancel.load(Ordering::SeqCst) && !next.stopped_by_person());
    }
}
