//! How many open pull requests one owner may have from RepoReaper when no HiveCore counts them.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use patchhive_product_core::hivecore_policy::hivecore_url;
use reqwest::Client;
use serde_json::{json, Value};

use crate::{db, pipeline::persist_run_phase, startup::poll_prs};

pub const SETTING: &str = "REAPER_MAX_OPEN_PRS_PER_OWNER";
const DEFAULT: usize = 3;

/// The limit, or why the setting makes no sense.
pub fn limit() -> Result<usize, String> {
    let set = std::env::var(SETTING).unwrap_or_default();
    match set.trim() {
        "" => Ok(DEFAULT),
        set => (set.parse().ok().filter(|limit| (1..=100).contains(limit)))
            .ok_or_else(|| format!("{SETTING} must be a whole number between 1 and 100")),
    }
}

/// Patches being made now, by owner. Each may become a pull request.
static UNDER_WAY: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);

fn under_way() -> MutexGuard<'static, Option<HashMap<String, usize>>> {
    UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner)
}

fn owner_of(repo: &str) -> String {
    let owner = repo.split('/').next().unwrap_or(repo);
    owner.to_ascii_lowercase()
}

/// Room for one pull request, until this is dropped. HiveCore keeps its own count.
pub struct Place(Option<String>);

impl Drop for Place {
    fn drop(&mut self) {
        let Some(owner) = &self.0 else { return };
        if let Some(count) = under_way().get_or_insert_default().get_mut(owner) {
            *count = count.saturating_sub(1);
        }
    }
}

impl Place {
    /// Count again, just before the pull request opens.
    pub async fn still_free(&self) -> Result<(), String> {
        let Some(owner) = &self.0 else { return Ok(()) };
        let open = open_now(owner).await?;
        let making = under_way().get_or_insert_default().get(owner).copied();
        room(owner, open, making.unwrap_or_default().saturating_sub(1))
    }
}

/// Take room for one more pull request to the owner of this repository, or say why there is none.
/// Waits for patches that are being made now, because not each becomes a pull request.
pub async fn claim(http: &Client, repo: &str) -> Result<Place, String> {
    if hivecore_url().is_some() {
        return Ok(Place(None));
    }
    let owner = owner_of(repo);
    let mut asked_github = false;
    loop {
        let open = open_now(&owner).await?;
        let (refusal, may_free_up) = {
            let mut under_way = under_way();
            let making = under_way
                .get_or_insert_default()
                .entry(owner.clone())
                .or_default();
            match room(&owner, open, *making) {
                Ok(()) => {
                    *making += 1;
                    return Ok(Place(Some(owner)));
                }
                Err(refusal) => (refusal, room(&owner, open, 0).is_ok()),
            }
        };
        if may_free_up {
            tokio::time::sleep(Duration::from_millis(500)).await;
            continue;
        }
        if asked_github || open == 0 {
            return Err(refusal);
        }
        // Someone may have closed or merged one since we last looked.
        poll_prs(http, Some(&owner)).await;
        asked_github = true;
    }
}

async fn open_now(owner: &str) -> Result<usize, String> {
    let count = db::open_pull_requests(owner).await;
    count.map_err(|error| format!("Could not count the open pull requests: {error:#}"))
}

fn room(owner: &str, open: usize, making: usize) -> Result<(), String> {
    let limit = limit()?;
    if open + making < limit {
        return Ok(());
    }
    Err(format!(
        "{owner} already has {open} open pull requests from RepoReaper, and the limit is {limit}. It frees up when one is closed or merged, and {SETTING} changes it."
    ))
}

/// Take the issues of owners without room out of `issues`, and say why, also in the run's
/// history.
pub async fn hold_full(http: &Client, issues: &mut Vec<Value>, run_id: &str) -> Vec<Value> {
    let mut refusals: HashMap<String, Option<String>> = HashMap::new();
    let mut held = Vec::new();
    for mut issue in std::mem::take(issues) {
        let repo = issue["repo"].as_str().unwrap_or_default().to_string();
        let owner = owner_of(&repo);
        if !refusals.contains_key(&owner) {
            let refusal = claim(http, &repo).await.err();
            if let Some(reason) = &refusal {
                persist_run_phase(run_id, "discover", &format!("Skipped {repo}. {reason}"));
            }
            refusals.insert(owner.clone(), refusal);
        }
        match &refusals[&owner] {
            Some(reason) => {
                issue["status"] = json!("held");
                issue["eligibility_reason"] = json!(reason);
                held.push(issue);
            }
            None => issues.push(issue),
        }
    }
    held
}
