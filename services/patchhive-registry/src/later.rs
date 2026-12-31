//! What became of a merged fix 30, 60 and 90 days later, read from GitHub.
//!
//! It says whether the lines of the fix are still there, and which commit changed them if not. It
//! doesn't say why, because a line can be replaced for a reason that is not the fix's fault.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use patchhive_product_core::github_api::github_api_base;
use reqwest::{StatusCode, Url};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{
    config::Watched,
    contributions::{ask, send, Outcome, PullRequest},
    db::RegistryStore,
    fix_lines::{Content, Fix, Lines},
    state::AppState,
};

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS later_checks (
    github_id INTEGER PRIMARY KEY,
    record_json TEXT NOT NULL
);";

pub const DAYS: [i64; 3] = [30, 60, 90];
/// Beyond these the answer is that it can't be told, so that one busy file can't use up what
/// GitHub allows in an hour.
const MOST_FILES: usize = 20;
const MOST_COMMITS: usize = 25;
const LARGEST_FILE: usize = 2_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fate {
    StillThere,
    Changed,
    Reverted,
    CannotTell,
}

/// The commit that changed or removed a line of the fix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub url: String,
    pub at: String,
    pub days_after_merge: i64,
    /// It says itself that it reverts the fix.
    pub reverts: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Later {
    /// By the number of days after the merge.
    pub checks: BTreeMap<i64, Fate>,
    pub change: Option<Change>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct LaterCounts {
    pub days: i64,
    pub still_there: usize,
    pub changed: usize,
    pub reverted: usize,
    pub cannot_tell: usize,
    /// Merged more recently than that, or not looked at yet.
    pub waiting: usize,
}

/// `merged` has one entry for each merged pull request.
pub fn count<'a>(merged: impl Iterator<Item = Option<&'a Later>> + Clone) -> Vec<LaterCounts> {
    DAYS.iter()
        .map(|&days| {
            let mut counts = LaterCounts {
                days,
                ..Default::default()
            };
            for later in merged.clone() {
                *match later.and_then(|later| later.checks.get(&days)) {
                    Some(Fate::StillThere) => &mut counts.still_there,
                    Some(Fate::Changed) => &mut counts.changed,
                    Some(Fate::Reverted) => &mut counts.reverted,
                    Some(Fate::CannotTell) => &mut counts.cannot_tell,
                    None => &mut counts.waiting,
                } += 1;
            }
            counts
        })
        .collect()
}

impl RegistryStore {
    pub fn later_checks(&self) -> Result<BTreeMap<i64, Later>> {
        let conn = self.pool.get()?;
        let mut all = conn.prepare("SELECT github_id, record_json FROM later_checks")?;
        let rows = all.query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
        rows.map(|row| {
            let (id, record) = row?;
            Ok((id, serde_json::from_str(&record)?))
        })
        .collect()
    }

    fn save_later(&self, id: i64, later: &Later) -> Result<()> {
        self.pool.get()?.execute(
            "INSERT OR REPLACE INTO later_checks (github_id, record_json) VALUES (?1, ?2)",
            params![id, serde_json::to_string(later)?],
        )?;
        Ok(())
    }
}

/// Looks at every fix that has a check due. One that fails is tried again in an hour.
pub async fn check_due(state: &AppState, watched: &Watched) -> Result<()> {
    let mut known = state.store.later_checks()?;
    for (id, _, pull) in state.store.pull_requests()? {
        if pull.outcome != Outcome::Merged || !pull.by_reaper {
            continue;
        }
        let later = known.remove(&id).unwrap_or_default();
        match check(state, watched, &pull, later).await {
            Ok(Some(later)) => state.store.save_later(id, &later)?,
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(url = pull.url, "could not look at a merged fix: {error:#}");
                // GitHub allows no more for now.
                if matches!(
                    status(&error),
                    Some(StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS)
                ) {
                    break;
                }
            }
        }
    }
    Ok(())
}

async fn check(
    state: &AppState,
    watched: &Watched,
    pull: &PullRequest,
    mut later: Later,
) -> Result<Option<Later>> {
    let merged_at = time(pull.finished_at.as_deref().context("merged at no time")?)?;
    let due: Vec<i64> = DAYS
        .into_iter()
        .filter(|days| !later.checks.contains_key(days))
        .filter(|days| merged_at + TimeDelta::days(*days) <= Utc::now())
        .collect();
    let Some(last) = due.last() else {
        return Ok(None);
    };
    let mut unknown = false;
    if later.change.is_none() {
        let until = merged_at + TimeDelta::days(*last);
        let github = GitHub {
            state,
            watched,
            pull,
        };
        match github.look(merged_at, until).await {
            Ok(Found::Intact) => {}
            Ok(Found::Unclear) => unknown = true,
            Ok(Found::Changed(change)) => later.change = Some(change),
            // Such as a branch that was deleted after the merge.
            Err(error) if status(&error) == Some(StatusCode::NOT_FOUND) => unknown = true,
            Err(error) => return Err(error),
        }
    }
    for days in due {
        let fate = match &later.change {
            _ if unknown => Fate::CannotTell,
            Some(change) if time(&change.at)? <= merged_at + TimeDelta::days(days) => {
                if change.reverts {
                    Fate::Reverted
                } else {
                    Fate::Changed
                }
            }
            _ => Fate::StillThere,
        };
        later.checks.insert(days, fate);
    }
    Ok(Some(later))
}

fn status(error: &anyhow::Error) -> Option<StatusCode> {
    error.downcast_ref::<reqwest::Error>()?.status()
}

fn time(text: &str) -> Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339(text)
        .context("GitHub gave a time in another form")?
        .to_utc())
}

/// Git and GitHub's button each write a sentence of their own.
fn reverts(pull: &PullRequest, message: &str, commits: [&str; 2]) -> bool {
    let name = format!("reverts {}#{}", pull.repository, pull.number).to_lowercase();
    let message = message.to_lowercase();
    commits
        .iter()
        .any(|sha| message.contains(&format!("this reverts commit {sha}")))
        || message.match_indices(&name).any(|(at, _)| {
            !message[at + name.len()..].starts_with(|next: char| next.is_ascii_digit())
        })
}

enum Found {
    Intact,
    Changed(Change),
    Unclear,
}

struct GitHub<'a> {
    state: &'a AppState,
    watched: &'a Watched,
    pull: &'a PullRequest,
}

#[derive(Deserialize)]
struct Merge {
    merge_commit_sha: Option<String>,
    head: Head,
    base: Branch,
}

#[derive(Deserialize)]
struct Head {
    sha: String,
}

#[derive(Deserialize)]
struct Branch {
    #[serde(rename = "ref")]
    name: String,
}

#[derive(Deserialize)]
struct File {
    filename: String,
    status: String,
    changes: u64,
    patch: Option<String>,
}

#[derive(Deserialize)]
struct Commit {
    sha: String,
    html_url: String,
    commit: CommitText,
}

#[derive(Deserialize)]
struct CommitText {
    message: String,
    committer: Signature,
}

#[derive(Deserialize)]
struct Signature {
    date: String,
}

#[derive(Deserialize)]
struct Comparison {
    behind_by: u64,
}

impl GitHub<'_> {
    /// The first commit that changed the fix, if that was before `until`.
    async fn look(&self, merged_at: DateTime<Utc>, until: DateTime<Utc>) -> Result<Found> {
        let number = self.pull.number.to_string();
        let merge: Merge = self.ask(&["pulls", &number], &[]).await?;
        let Some(merge_sha) = merge.merge_commit_sha.clone() else {
            return Ok(Found::Unclear);
        };
        let files: Vec<File> = self
            .ask(&["pulls", &number, "files"], &[("per_page", "100")])
            .await?;
        // One that only got another name has no lines to look for.
        let files: Vec<File> = files.into_iter().filter(|file| file.changes > 0).collect();
        if files.is_empty() || files.len() > MOST_FILES {
            return Ok(Found::Unclear);
        }
        let mut first: Option<Change> = None;
        for file in &files {
            let path = &file.filename;
            let fix = if file.status == "removed" {
                Fix::Removed
            } else {
                let merged = self.content(path, &merge_sha).await?;
                match (merged, &file.patch) {
                    (Content::Text(merged), Some(patch)) => match Lines::find(patch, merged) {
                        Some(lines) => Fix::Lines(lines),
                        None => return Ok(Found::Unclear),
                    },
                    _ => return Ok(Found::Unclear),
                }
            };
            match fix.is_in(&self.content(path, &merge.base.name).await?) {
                Some(true) => continue,
                None => return Ok(Found::Unclear),
                Some(false) => {}
            }
            match self
                .first_change(&fix, path, &merge, &merge_sha, merged_at, until)
                .await?
            {
                Found::Intact => {}
                Found::Unclear => return Ok(Found::Unclear),
                Found::Changed(change) => {
                    let earlier = match &first {
                        Some(first) => time(&change.at)? < time(&first.at)?,
                        None => true,
                    };
                    if earlier {
                        first = Some(change);
                    }
                }
            }
        }
        Ok(first.map_or(Found::Intact, Found::Changed))
    }

    /// The fix is not in the branch as it is now. A commit from a branch that split off before the
    /// merge never had the fix, so it changed nothing, whatever its date is.
    async fn first_change(
        &self,
        fix: &Fix,
        path: &str,
        merge: &Merge,
        merge_sha: &str,
        merged_at: DateTime<Utc>,
        until: DateTime<Utc>,
    ) -> Result<Found> {
        let since = merged_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let query = [
            ("sha", merge.base.name.as_str()),
            ("path", path),
            ("since", &since),
            ("per_page", "100"),
        ];
        let commits: Vec<Commit> = self.ask(&["commits"], &query).await?;
        if commits.len() == 100 {
            return Ok(Found::Unclear);
        }
        let mut dated = commits
            .into_iter()
            .map(|commit| Ok((time(&commit.commit.committer.date)?, commit)))
            .collect::<Result<Vec<_>>>()?;
        dated.sort_by_key(|(at, _)| *at);
        let (before, after): (Vec<_>, Vec<_>) = dated.into_iter().partition(|(at, _)| *at <= until);
        if before.len() > MOST_COMMITS {
            return Ok(Found::Unclear);
        }
        for (at, commit) in before {
            match fix.is_in(&self.content(path, &commit.sha).await?) {
                Some(true) => continue,
                None => return Ok(Found::Unclear),
                Some(false) => {}
            }
            let range = format!("{merge_sha}...{}", commit.sha);
            let comparison: Comparison =
                self.ask(&["compare", &range], &[("per_page", "1")]).await?;
            if comparison.behind_by == 0 {
                return Ok(Found::Changed(Change {
                    reverts: reverts(
                        self.pull,
                        &commit.commit.message,
                        [merge_sha, &merge.head.sha],
                    ),
                    url: commit.html_url,
                    at: commit.commit.committer.date,
                    days_after_merge: (at - merged_at).num_days(),
                }));
            }
        }
        // It is gone now. Without a later commit to explain that, the time isn't known.
        Ok(if after.is_empty() {
            Found::Unclear
        } else {
            Found::Intact
        })
    }

    fn url(&self, path: &[&str], query: &[(&str, &str)]) -> Result<Url> {
        let mut url = Url::parse(&format!(
            "{}/repos/{}",
            github_api_base(),
            self.pull.repository
        ))?;
        url.path_segments_mut()
            .ok()
            .context("GitHub's address takes no path")?
            .extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        Ok(url)
    }

    async fn ask<T: serde::de::DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
    ) -> Result<T> {
        ask(self.state, self.watched, self.url(path, query)?.as_str()).await
    }

    async fn content(&self, path: &str, at: &str) -> Result<Content> {
        let parts: Vec<&str> = ["contents"].into_iter().chain(path.split('/')).collect();
        let url = self.url(&parts, &[("ref", at)])?;
        let raw = "application/vnd.github.raw+json";
        let answer = send(self.state, self.watched, url.as_str(), raw).await?;
        if answer.status() == StatusCode::NOT_FOUND {
            return Ok(Content::Missing);
        }
        let mut answer = answer.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(part) = answer.chunk().await? {
            bytes.extend_from_slice(&part);
            if bytes.len() > LARGEST_FILE {
                return Ok(Content::Unreadable);
            }
        }
        Ok(String::from_utf8(bytes).map_or(Content::Unreadable, Content::Text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_merged_fix_is_counted_once_for_each_time() {
        let mut one = Later::default();
        one.checks.insert(30, Fate::StillThere);
        one.checks.insert(60, Fate::Changed);
        let counts = count([Some(&one), None].into_iter());
        assert_eq!((counts[0].still_there, counts[0].waiting), (1, 1));
        assert_eq!((counts[1].changed, counts[1].waiting), (1, 1));
        assert_eq!((counts[2].days, counts[2].waiting), (90, 2));
    }

    #[test]
    fn a_revert_is_one_only_when_the_commit_names_this_fix() {
        let pull: PullRequest = serde_json::from_value(serde_json::json!({
            "repository": "Them/a", "number": 26, "title": "", "url": "", "outcome": "merged",
            "draft": false, "opened_at": "", "finished_at": null, "merged_by": null,
            "additions": 1, "deletions": 1, "changed_files": 1, "issue": 1, "by_reaper": true,
        }))
        .unwrap();
        let says = |message| reverts(&pull, message, ["abc1", "def2"]);
        assert!(says("Revert \"fix\"\n\nThis reverts commit def2."));
        assert!(says("Revert \"fix\" (#30)\n\nReverts them/a#26"));
        assert!(!says("Reverts them/a#264"));
        assert!(!says("This reverts commit 9999."));
        assert!(!says("Rename the filter, see them/a#26"));
    }
}
