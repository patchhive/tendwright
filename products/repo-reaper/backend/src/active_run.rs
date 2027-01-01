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
