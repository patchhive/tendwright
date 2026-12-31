//! The public list of repositories whose owners asked PatchHive to stay away.
//!
//! Every product fetches the list itself and stores it with the operator's own policy, so
//! an install without HiveCore respects it too. A product that writes to GitHub must also
//! call [`write_refusal`]: without a recent list it cannot know who opted out.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};

use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{repo_policy, scope_policy::stored_repo_name, startup::StartupCheck};

const LIST_URL: &str = "https://registry.patchhive.dev/v1/public/repository-opt-outs";
const SWITCH: &str = "PATCHHIVE_OPT_OUT_LIST";
const SOURCE: &str = "patchhive.dev";
const TABLE: &str = "patchhive_opt_out_list";
pub(crate) const CHECK: &str = "public_opt_out_list";
const MAX_AGE_HOURS: i64 = 24;
const MAX_LIST_BYTES: usize = 16 * 1024 * 1024;

/// The result of the last attempt to fetch the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum OptOutListState {
    /// The operator turned the list off.
    Off {
        checked_at: String,
    },
    Read {
        checked_at: String,
        active: u32,
        revoked: u32,
        /// Entries without a usable repository name. They could not be applied.
        rejected: u32,
    },
    Failed {
        checked_at: String,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptOutListStatus {
    #[serde(flatten)]
    pub state: OptOutListState,
    /// When the stored list was made. A failed attempt does not change it.
    pub list_from: Option<String>,
    /// True when the stored list is recent enough to rely on.
    pub current: bool,
}

/// True when the operator turned the list off. A product that writes to GitHub may then write
/// only where its own account is an administrator.
pub fn switched_off() -> bool {
    std::env::var(SWITCH).is_ok_and(|value| value.trim().eq_ignore_ascii_case("off"))
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Fetch the list into this database now, and keep it up to date from then on.
///
/// Waits a few seconds for the first list, so that a product does not start by scanning a
/// repository that opted out. Products that share a database share one reader.
pub async fn start(db_path: &Path) -> StartupCheck {
    static STARTED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    static UNREACHABLE: AtomicBool = AtomicBool::new(false);

    let first = STARTED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(db_path.to_path_buf());
    if first {
        let path = db_path.to_path_buf();
        let reader = tokio::spawn(async move {
            refresh(&path).await;
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(interval()).await;
                    refresh(&path).await;
                }
            });
        });
        // Do not make every database wait for a server that did not answer the first.
        if !UNREACHABLE.load(Ordering::Relaxed)
            && tokio::time::timeout(Duration::from_secs(5), reader)
                .await
                .is_err()
        {
            UNREACHABLE.store(true, Ordering::Relaxed);
        }
    }
    startup_check(db_path)
}

/// Startup checks with the list's state as it is now, not as it was at the start.
pub fn with_current_state(mut checks: Vec<StartupCheck>, db_path: &Path) -> Vec<StartupCheck> {
    checks.retain(|check| check.code.as_deref() != Some(CHECK));
    checks.push(startup_check(db_path));
    checks
}

fn startup_check(db_path: &Path) -> StartupCheck {
    let status = match open(db_path).and_then(|conn| status(&conn)) {
        Ok(status) => status,
        Err(error) => {
            return StartupCheck::error(format!(
                "Could not read the state of the public opt-out list: {error:#}"
            ))
            .with_identity(CHECK, "unreadable")
        }
    };
    if switched_off() {
        return StartupCheck::warn(format!(
            "{SWITCH}=off, so this install does not read new public opt-outs. The ones it already has still count, and RepoReaper writes only to repositories that its GitHub account administers."
        ))
        .with_identity(CHECK, "off");
    }
    let failure = match &status {
        Some(OptOutListStatus {
            state: OptOutListState::Failed { reason, .. },
            ..
        }) => format!(" The last attempt failed: {reason}."),
        _ => String::new(),
    };
    match status {
        Some(OptOutListStatus {
            current: true,
            list_from: Some(from),
            ..
        }) => {
            let message = format!("The public opt-out list is from {from}.{failure}");
            if failure.is_empty() {
                StartupCheck::ok(message).with_identity(CHECK, "current")
            } else {
                StartupCheck::warn(message).with_identity(CHECK, "update_failed")
            }
        }
        _ => StartupCheck::warn(format!(
            "There is no recent public opt-out list. Reading goes on, but RepoReaper writes nothing to GitHub until there is one.{failure}"
        ))
        .with_identity(CHECK, "missing"),
    }
}

fn interval() -> Duration {
    let seconds = setting("HIVE_CORE_OPT_OUT_SYNC_INTERVAL_SECONDS")
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(300);
    Duration::from_secs(seconds.clamp(30, 3_600))
}

async fn refresh(db_path: &Path) {
    let checked_at = now();
    let result = if switched_off() {
        open(db_path).and_then(|conn| save(&conn, &OptOutListState::Off { checked_at }, None))
    } else {
        match fetch().await {
            Ok(list) => {
                open(db_path).and_then(|mut conn| apply(&mut conn, &list, Utc::now()).map(|_| ()))
            }
            Err(error) => Err(error),
        }
    };
    let Err(error) = result else { return };
    tracing::warn!("Could not update the public opt-out list: {error:#}");
    let failed = OptOutListState::Failed {
        checked_at: now(),
        reason: format!("{error:#}"),
    };
    if let Err(error) = open(db_path).and_then(|conn| save(&conn, &failed, None)) {
        tracing::error!("Could not record the public opt-out list's state: {error:#}");
    }
}

async fn fetch() -> Result<Value> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .user_agent("PatchHive-OptOutList")
        .build()?;
    let own_url = setting("PATCHHIVE_OPT_OUT_FEED_URL");
    let mut request = client.get(own_url.as_deref().unwrap_or(LIST_URL));
    // The public list needs no key. An operator's own registry may still ask for one.
    if let (Some(_), Some(key)) = (&own_url, setting("PATCHHIVE_OPT_OUT_SYNC_KEY")) {
        request = request.header("x-patchhive-opt-out-sync-key", key);
    }
    let mut response = request
        .send()
        .await
        .and_then(|response| response.error_for_status())
        // An operator's own address may hold a secret.
        .map_err(reqwest::Error::without_url)?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            body.len() + chunk.len() <= MAX_LIST_BYTES,
            "the list is larger than {MAX_LIST_BYTES} bytes"
        );
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).context("the list is not JSON")
}

fn open(db_path: &Path) -> Result<Connection> {
    let conn = crate::sqlite::open_private(db_path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    repo_policy::init_schema(&conn)?;
    init_schema(&conn)?;
    Ok(conn)
}

fn init_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS {TABLE} (
            singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
            state_json TEXT NOT NULL,
            list_from TEXT
        );"
    ))?;
    Ok(())
}

fn save(conn: &Connection, state: &OptOutListState, list_from: Option<&str>) -> Result<()> {
    conn.execute(
        &format!(
            "INSERT INTO {TABLE} (singleton, state_json, list_from) VALUES (1, ?1, ?2)
             ON CONFLICT(singleton) DO UPDATE SET state_json = excluded.state_json,
               list_from = COALESCE(excluded.list_from, list_from)"
        ),
        params![serde_json::to_string(state)?, list_from],
    )?;
    Ok(())
}

/// Store every usable entry. One bad entry must not cost another owner their opt-out.
fn apply(conn: &mut Connection, list: &Value, now: DateTime<Utc>) -> Result<OptOutListState> {
    // v1 is the keyed list for HiveCore, which older registries still serve.
    let entries = match list["schema_version"].as_str() {
        Some("patchhive.repository-opt-outs.v2") => &list["entries"],
        Some("patchhive.repository-opt-outs.v1") => &list["assertions"],
        other => bail!("unsupported list version {other:?}"),
    };
    let entries = entries.as_array().context("the list has no entries")?;
    let made_at = time(&list["generated_at"]).context("the list does not say when it was made")?;
    // A clock that runs ahead must not make a list look newer than it can be.
    let made_at = made_at.min(now);

    let (mut active, mut revoked, mut rejected) = (0, 0, 0);
    let transaction = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for entry in entries {
        let Some(repository) = entry["repository"].as_str().and_then(stored_repo_name) else {
            rejected += 1;
            continue;
        };
        let updated_at = format_time(time(&entry["updated_at"]).unwrap_or(made_at).min(made_at));
        let state = entry["state"]
            .as_str()
            .or_else(|| entry["lifecycle"]["state"].as_str());
        // Anything but a clear withdrawal counts as "stay away".
        if state == Some("revoked") {
            repo_policy::revoke_verified_opt_out(&transaction, &repository, SOURCE, &updated_at)?;
            revoked += 1;
        } else {
            repo_policy::upsert_verified_opt_out(
                &transaction,
                &repository,
                SOURCE,
                "The owner opted out publicly.",
                &updated_at,
            )?;
            active += 1;
        }
    }
    if rejected > 0 {
        tracing::warn!("The public opt-out list has {rejected} entries without a usable name");
    }
    let state = OptOutListState::Read {
        checked_at: format_time(now),
        active,
        revoked,
        rejected,
    };
    save(&transaction, &state, Some(&format_time(made_at)))?;
    transaction.commit()?;
    Ok(state)
}

/// What is known about the list. `None` until the first attempt has finished.
pub fn status(conn: &Connection) -> Result<Option<OptOutListStatus>> {
    init_schema(conn)?;
    let row = conn
        .query_row(
            &format!("SELECT state_json, list_from FROM {TABLE} WHERE singleton = 1"),
            [],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()?;
    let Some((state, list_from)) = row else {
        return Ok(None);
    };
    let current = list_from
        .as_deref()
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .is_some_and(|from| (Utc::now() - from.to_utc()).num_hours() < MAX_AGE_HOURS);
    Ok(Some(OptOutListStatus {
        state: serde_json::from_str(&state).context("unreadable opt-out list state")?,
        list_from,
        current,
    }))
}

/// Why nothing may be written to GitHub now, if so.
///
/// This is about the list as a whole. Ask [`repo_policy`] about one repository, and see
/// [`switched_off`] for an install without the list.
pub fn write_refusal(conn: &Connection) -> Result<Option<String>> {
    if switched_off() {
        return Ok(None);
    }
    Ok(match status(conn)? {
        Some(status) if status.current => None,
        Some(OptOutListStatus {
            list_from: Some(from),
            ..
        }) => Some(format!(
            "The public opt-out list is from {from}, more than {MAX_AGE_HOURS} hours ago. Nothing is written to GitHub until it can be updated."
        )),
        _ => Some(
            "The public opt-out list has not been read yet. Nothing is written to GitHub until it has."
                .into(),
        ),
    })
}

fn time(value: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()
        .map(|time| time.to_utc())
}

/// One fixed format, because stored times are compared as text.
fn format_time(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Micros, false)
}

fn now() -> String {
    format_time(Utc::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeDelta;
    use serde_json::json;

    fn database() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        repo_policy::init_schema(&conn).unwrap();
        init_schema(&conn).unwrap();
        conn
    }

    fn list(entries: Value, made_at: DateTime<Utc>) -> Value {
        json!({
            "schema_version": "patchhive.repository-opt-outs.v2",
            "generated_at": made_at.to_rfc3339(),
            "entries": entries,
        })
    }

    fn allowed(conn: &Connection, repository: &str) -> bool {
        repo_policy::evaluate(conn, repository, "test", "scan")
            .unwrap()
            .allowed
    }

    #[test]
    fn one_bad_entry_does_not_stop_the_others() {
        let mut conn = database();
        let at = "2026-12-30T10:00:00Z";
        let entries = json!([
            {"repository": "not a name", "state": "active", "updated_at": at},
            {"state": "active"},
            7,
            {"repository": "Acme/One", "state": "active", "updated_at": at},
            {"repository": "acme/two", "state": "something new", "updated_at": at},
            {"repository": "acme/three", "state": "active"},
            {"repository": "acme/four", "state": "revoked", "updated_at": at},
        ]);
        let state = apply(&mut conn, &list(entries, Utc::now()), Utc::now()).unwrap();
        assert!(matches!(
            state,
            OptOutListState::Read {
                active: 3,
                revoked: 1,
                rejected: 3,
                ..
            }
        ));
        for repository in ["acme/one", "acme/two", "acme/three"] {
            assert!(!allowed(&conn, repository), "{repository}");
        }
        assert!(allowed(&conn, "acme/four"));
    }

    #[test]
    fn a_withdrawn_opt_out_clears_and_an_older_list_cannot_undo_it() {
        let mut conn = database();
        let entry = |state: &str, at: &str| json!([{"repository": "acme/one", "state": state, "updated_at": at}]);
        let now = Utc::now();
        apply(
            &mut conn,
            &list(entry("active", "2026-12-01T10:00:00Z"), now),
            now,
        )
        .unwrap();
        assert!(!allowed(&conn, "acme/one"));
        apply(
            &mut conn,
            &list(entry("revoked", "2026-11-30T10:00:00Z"), now),
            now,
        )
        .unwrap();
        assert!(!allowed(&conn, "acme/one"), "an older withdrawal won");
        // Same moment as a later time in another zone, which plain text would get wrong.
        apply(
            &mut conn,
            &list(entry("revoked", "2026-12-01T05:30:00-05:00"), now),
            now,
        )
        .unwrap();
        assert!(allowed(&conn, "acme/one"));
    }

    #[test]
    fn a_failed_update_keeps_the_list_and_its_age() {
        let mut conn = database();
        assert!(write_refusal(&conn).unwrap().is_some(), "no list yet");
        let now = Utc::now();
        apply(&mut conn, &list(json!([]), now), now).unwrap();
        assert_eq!(write_refusal(&conn).unwrap(), None);
        let failed = OptOutListState::Failed {
            checked_at: format_time(now),
            reason: "no answer".into(),
        };
        save(&conn, &failed, None).unwrap();
        let status = status(&conn).unwrap().unwrap();
        assert_eq!((status.state, status.current), (failed, true));
        assert_eq!(write_refusal(&conn).unwrap(), None);
    }

    #[test]
    fn an_old_list_stops_writing_even_when_it_was_just_fetched() {
        let mut conn = database();
        let now = Utc::now();
        apply(&mut conn, &list(json!([]), now - TimeDelta::hours(25)), now).unwrap();
        assert!(write_refusal(&conn).unwrap().unwrap().contains("24 hours"));
        apply(&mut conn, &list(json!([]), now + TimeDelta::days(9)), now).unwrap();
        let from = status(&conn).unwrap().unwrap().list_from.unwrap();
        assert_eq!(from, format_time(now), "a future date was believed");
    }

    #[test]
    fn a_list_that_is_not_a_list_is_refused() {
        let mut conn = database();
        let now = Utc::now();
        for bad in [
            json!({}),
            json!({"schema_version": "patchhive.repository-opt-outs.v9", "entries": []}),
            json!({"schema_version": "patchhive.repository-opt-outs.v2", "generated_at": now.to_rfc3339()}),
            json!({"schema_version": "patchhive.repository-opt-outs.v2", "entries": []}),
        ] {
            assert!(apply(&mut conn, &bad, now).is_err(), "{bad}");
        }
        assert!(write_refusal(&conn).unwrap().is_some());
    }

    #[test]
    fn the_keyed_list_of_an_older_registry_still_works() {
        let mut conn = database();
        let now = Utc::now();
        let old = json!({
            "schema_version": "patchhive.repository-opt-outs.v1",
            "generated_at": now.to_rfc3339(),
            "assertions": [{
                "repository": "acme/one", "actor_login": "owner", "reason": "private words",
                "lifecycle": {"state": "active", "asserted_at": now.to_rfc3339()},
                "verified_at": now.to_rfc3339(), "updated_at": now.to_rfc3339(),
            }],
        });
        apply(&mut conn, &old, now).unwrap();
        assert!(!allowed(&conn, "acme/one"));
        let notes = &repo_policy::entries_for(&conn, "acme/one").unwrap()[0].notes;
        assert!(!notes.contains("private words"));
    }
}
