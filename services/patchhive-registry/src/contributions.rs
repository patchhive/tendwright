//! The pull requests of the watched account, read from GitHub, and what they add up to.
//!
//! Only what anyone can check on GitHub counts here. No install reports a number.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use anyhow::{bail, ensure, Context, Result};
use chrono::Utc;
use patchhive_product_core::github_api::github_api_base;
use reqwest::Url;
use rusqlite::{params, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::{
    config::Watched,
    db::RegistryStore,
    later::{self, Later, LaterCounts},
    models::{RepositoryOptOutAssertion, RepositoryOptOutState},
    state::AppState,
};

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS pull_requests (
    github_id INTEGER PRIMARY KEY,
    repository TEXT NOT NULL,
    repository_id INTEGER NOT NULL,
    seen_updated_at TEXT NOT NULL,
    record_json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS github_reads (
    outcome TEXT PRIMARY KEY,
    at TEXT NOT NULL
);
"#;

/// A share of so few pull requests would say more about luck than about quality.
pub const ENOUGH_FOR_A_SHARE: usize = 20;
/// GitHub's search gives no more than this.
const SEARCH_LIMIT: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Open,
    Merged,
    ClosedWithoutMerge,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PullRequest {
    pub repository: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub outcome: Outcome,
    pub draft: bool,
    pub opened_at: String,
    pub finished_at: Option<String>,
    pub merged_by: Option<String>,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
    /// The issue it was made for.
    pub issue: Option<u64>,
    /// Whether RepoReaper made it. The account has other pull requests too.
    pub by_reaper: bool,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Counts {
    pub opened: usize,
    pub open: usize,
    pub merged: usize,
    pub closed_without_merge: usize,
    /// Repositories with at least one merged pull request.
    pub repositories_helped: usize,
    /// Null until enough of them are finished.
    pub merged_percent: Option<usize>,
    /// What became of the merged ones after 30, 60 and 90 days.
    pub later: Vec<LaterCounts>,
}

/// What the site and the API show.
#[derive(Serialize)]
pub struct View {
    pub schema_version: &'static str,
    pub account: Option<String>,
    /// When GitHub last gave a complete answer.
    pub checked_at: Option<String>,
    /// In repositories of other people.
    pub others: Counts,
    /// In repositories of the people who make Tendwright.
    pub own: Counts,
    /// Newest first. A repository that opted out is counted, and is not named.
    pub pull_requests: Vec<Shown>,
    pub not_named: usize,
}

#[derive(Clone, Serialize)]
pub struct Shown {
    pub own_repository: bool,
    /// Null until the first check after a merge.
    pub later: Option<Later>,
    #[serde(flatten)]
    pub pull: PullRequest,
}

pub fn view(state: &AppState) -> Result<View> {
    let own = state.watched.as_ref().map_or(&[][..], |watch| &watch.own);
    let mut view = summarize(
        state.store.pull_requests()?,
        state.store.later_checks()?,
        &state.store.repository_opt_outs_with_ids()?,
        own,
    );
    view.account = state.watched.as_ref().map(|watch| watch.account.clone());
    view.checked_at = state.store.last_read()?;
    Ok(view)
}

fn summarize(
    pulls: Vec<(i64, i64, PullRequest)>,
    mut checks: BTreeMap<i64, Later>,
    opted_out: &[(Option<i64>, RepositoryOptOutAssertion)],
    own: &[String],
) -> View {
    let hidden = |id: i64, pull: &PullRequest| {
        opted_out.iter().any(|(listed, entry)| {
            // As installs do, take a state that can't be read for an opt-out.
            !matches!(entry.lifecycle, RepositoryOptOutState::Revoked { .. })
                && (*listed == Some(id) || entry.repository.eq_ignore_ascii_case(&pull.repository))
        })
    };
    let (mut named, mut ours, mut theirs, mut not_named) = (Vec::new(), Vec::new(), Vec::new(), 0);
    for (id, repository_id, pull) in pulls {
        if !pull.by_reaper {
            continue;
        }
        let owner = pull.repository.split('/').next().unwrap_or_default();
        let own_repository = own.contains(&owner.to_lowercase());
        let group = if own_repository {
            &mut ours
        } else {
            &mut theirs
        };
        let later = checks.remove(&id);
        group.push((pull.clone(), later.clone()));
        if hidden(repository_id, &pull) {
            not_named += 1;
        } else {
            named.push(Shown {
                own_repository,
                later,
                pull,
            });
        }
    }
    named.sort_by(|a, b| b.pull.opened_at.cmp(&a.pull.opened_at));
    View {
        schema_version: "patchhive.contributions.v1",
        account: None,
        checked_at: None,
        others: count(&theirs),
        own: count(&ours),
        pull_requests: named,
        not_named,
    }
}

fn count(pulls: &[(PullRequest, Option<Later>)]) -> Counts {
    let with = |outcome| {
        pulls
            .iter()
            .filter(move |(pull, _)| pull.outcome == outcome)
    };
    let merged = with(Outcome::Merged).count();
    let closed_without_merge = with(Outcome::ClosedWithoutMerge).count();
    let finished = merged + closed_without_merge;
    Counts {
        opened: pulls.len(),
        open: with(Outcome::Open).count(),
        merged,
        closed_without_merge,
        repositories_helped: with(Outcome::Merged)
            .map(|(pull, _)| pull.repository.to_lowercase())
            .collect::<BTreeSet<_>>()
            .len(),
        merged_percent: (finished >= ENOUGH_FOR_A_SHARE).then(|| merged * 100 / finished),
        later: later::count(with(Outcome::Merged).map(|(_, later)| later.as_ref())),
    }
}

impl RegistryStore {
    /// Each with its own id and its repository's.
    pub fn pull_requests(&self) -> Result<Vec<(i64, i64, PullRequest)>> {
        let conn = self.pool.get()?;
        let mut all =
            conn.prepare("SELECT github_id, repository_id, record_json FROM pull_requests")?;
        let rows = all.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?))
        })?;
        rows.map(|row| {
            let (id, repository_id, record) = row?;
            Ok((id, repository_id, serde_json::from_str(&record)?))
        })
        .collect()
    }

    fn last_read(&self) -> Result<Option<String>> {
        Ok(self
            .pool
            .get()?
            .query_row(
                "SELECT at FROM github_reads WHERE outcome='complete'",
                [],
                |row| row.get(0),
            )
            .optional()?)
    }

    fn knows(&self, found: &Found) -> Result<bool> {
        Ok(self
            .pool
            .get()?
            .prepare("SELECT 1 FROM pull_requests WHERE github_id=?1 AND seen_updated_at=?2")?
            .exists(params![found.id, found.updated_at])?)
    }

    fn save_pull(&self, found: &Found, repository_id: i64, pull: &PullRequest) -> Result<()> {
        self.pool.get()?.execute(
            "INSERT OR REPLACE INTO pull_requests
             (github_id, repository, repository_id, seen_updated_at, record_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                found.id,
                pull.repository,
                repository_id,
                found.updated_at,
                serde_json::to_string(pull)?
            ],
        )?;
        Ok(())
    }

    /// `all` is every pull request that is public now. One that is gone from GitHub, or whose
    /// repository became private, can't be checked by anyone, so it goes from here too.
    fn finish_read(&self, all: Option<&[Found]>) -> Result<()> {
        let conn = self.pool.get()?;
        let change = conn.unchecked_transaction()?;
        if let Some(all) = all {
            let ids = serde_json::to_string(&all.iter().map(|found| found.id).collect::<Vec<_>>())?;
            change.execute(
                "DELETE FROM pull_requests WHERE github_id NOT IN (SELECT value FROM json_each(?1))",
                [ids],
            )?;
            change.execute(
                "DELETE FROM later_checks
                 WHERE github_id NOT IN (SELECT github_id FROM pull_requests)",
                [],
            )?;
        }
        change.execute(
            "INSERT OR REPLACE INTO github_reads (outcome, at) VALUES ('complete', ?1)",
            [Utc::now().to_rfc3339()],
        )?;
        change.commit()?;
        Ok(())
    }
}

pub async fn every_hour(state: Arc<AppState>) {
    let Some(watched) = &state.watched else {
        return;
    };
    let mut hourly = tokio::time::interval(Duration::from_secs(60 * 60));
    loop {
        hourly.tick().await;
        match read(&state, watched).await {
            Ok(changed) => {
                tracing::info!(changed, "pull requests read from GitHub");
                if let Err(error) = later::check_due(&state, watched).await {
                    tracing::warn!("could not look at the merged fixes: {error:#}");
                }
            }
            // What was read before stays, and the pages say how old it is.
            Err(error) => tracing::warn!("could not read pull requests from GitHub: {error:#}"),
        }
    }
}

#[derive(Deserialize)]
struct SearchAnswer {
    total_count: usize,
    incomplete_results: bool,
    items: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    id: i64,
    number: u64,
    updated_at: String,
    repository_url: String,
}

#[derive(Deserialize)]
struct Login {
    login: String,
}

#[derive(Deserialize)]
struct Head {
    #[serde(rename = "ref")]
    branch: String,
}

#[derive(Deserialize)]
struct Base {
    repo: Repository,
}

#[derive(Deserialize)]
struct Repository {
    id: i64,
    full_name: String,
    private: bool,
}

#[derive(Deserialize)]
struct Detail {
    number: u64,
    title: String,
    body: Option<String>,
    html_url: String,
    state: String,
    #[serde(default)]
    draft: bool,
    user: Login,
    head: Head,
    base: Base,
    created_at: String,
    closed_at: Option<String>,
    merged_at: Option<String>,
    merged_by: Option<Login>,
    additions: u64,
    deletions: u64,
    changed_files: u64,
}

/// Asks GitHub for every public pull request of the account, and for the details of those that
/// changed. What was saved stays saved when it stops halfway, so the next hour goes on from there.
async fn read(state: &AppState, watched: &Watched) -> Result<usize> {
    let mut all: Vec<Found> = Vec::new();
    let mut total = 0;
    for page in 1..=SEARCH_LIMIT / 100 {
        let query = format!("type:pr author:{} is:public", watched.account);
        let url = Url::parse_with_params(
            &format!("{}/search/issues", github_api_base()),
            [
                ("q", query.as_str()),
                ("sort", "updated"),
                ("per_page", "100"),
                ("page", &page.to_string()),
            ],
        )?;
        let answer: SearchAnswer = ask(state, watched, url.as_str()).await?;
        ensure!(!answer.incomplete_results, "GitHub's search gave up early");
        total = answer.total_count;
        let last = answer.items.len() < 100;
        all.extend(answer.items);
        if last {
            break;
        }
    }
    let mut changed = 0;
    for found in &all {
        if state.store.knows(found)? {
            continue;
        }
        // Take only the name from the answer, so that the token goes to GitHub alone.
        let name = found
            .repository_url
            .rsplit_once("/repos/")
            .and_then(|(_, name)| patchhive_product_core::scope_policy::normalize_repo_name(name))
            .context("GitHub's search named no repository")?;
        let url = format!("{}/repos/{name}/pulls/{}", github_api_base(), found.number);
        let detail: Detail = ask(state, watched, &url).await?;
        if detail.base.repo.private {
            continue;
        }
        let repository_id = detail.base.repo.id;
        let pull = record(detail, &watched.account);
        state.store.save_pull(found, repository_id, &pull)?;
        changed += 1;
    }
    let complete = all.len() == total;
    if !complete && total < SEARCH_LIMIT {
        bail!("GitHub's search said {total} and gave {}", all.len());
    }
    state.store.finish_read(complete.then_some(&all[..]))?;
    Ok(changed)
}

pub async fn ask<T: DeserializeOwned>(state: &AppState, watched: &Watched, url: &str) -> Result<T> {
    send(state, watched, url, "application/vnd.github+json")
        .await?
        .error_for_status()?
        .json()
        .await
        .context("GitHub's answer has another form")
}

pub async fn send(
    state: &AppState,
    watched: &Watched,
    url: &str,
    accept: &str,
) -> Result<reqwest::Response> {
    let mut request = state
        .http
        .get(url)
        .header("Accept", accept)
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("User-Agent", "patchhive-registry/0.1");
    if let Some(token) = &watched.token {
        request = request.bearer_auth(token);
    }
    Ok(request.send().await?)
}

fn record(detail: Detail, account: &str) -> PullRequest {
    let issue = detail
        .head
        .branch
        .strip_prefix("reaper/issue-")
        .and_then(|number| number.parse().ok());
    // The account also carries the work of people and of other tools. RepoReaper names its
    // branch after the issue and signs each description.
    let signed = detail
        .body
        .is_some_and(|body| body.contains("RepoReaper by"));
    let by_reaper = issue.is_some() && signed && detail.user.login.eq_ignore_ascii_case(account);
    PullRequest {
        outcome: match (&detail.merged_at, detail.state.as_str()) {
            (Some(_), _) => Outcome::Merged,
            (None, "open") => Outcome::Open,
            _ => Outcome::ClosedWithoutMerge,
        },
        repository: detail.base.repo.full_name,
        number: detail.number,
        title: detail.title,
        url: detail.html_url,
        draft: detail.draft,
        opened_at: detail.created_at,
        finished_at: detail.merged_at.or(detail.closed_at),
        merged_by: detail.merged_by.map(|person| person.login),
        additions: detail.additions,
        deletions: detail.deletions,
        changed_files: detail.changed_files,
        issue,
        by_reaper,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pull(repository: &str, outcome: Outcome) -> (i64, i64, PullRequest) {
        let state = if outcome == Outcome::Open {
            "open"
        } else {
            "closed"
        };
        let mut detail = detail(repository);
        detail.state = state.into();
        if outcome == Outcome::Merged {
            detail.merged_at = Some("2026-07-02T00:00:00Z".into());
        }
        (1, 7, record(detail, "bot"))
    }

    fn detail(repository: &str) -> Detail {
        serde_json::from_value(json!({
            "number": 3, "title": "fix", "body": "*RepoReaper by [PatchHive](x)*",
            "html_url": "https://github.com/x", "state": "open", "user": { "login": "Bot" },
            "head": { "ref": "reaper/issue-12" }, "created_at": "2026-07-01T00:00:00Z",
            "base": { "repo": { "id": 7, "full_name": repository, "private": false } },
            "closed_at": null, "merged_at": null, "merged_by": null,
            "additions": 1, "deletions": 1, "changed_files": 1,
        }))
        .unwrap()
    }

    #[test]
    fn only_a_signed_pull_request_from_its_own_branch_is_repo_reapers() {
        let made = record(detail("a/b"), "bot");
        assert!(made.by_reaper);
        assert_eq!(made.issue, Some(12));
        let mut unsigned = detail("a/b");
        unsigned.body = None;
        let mut branch = detail("a/b");
        branch.head.branch = "claude/issue-12".into();
        let mut person = detail("a/b");
        person.user.login = "someone".into();
        for other in [unsigned, branch, person] {
            assert!(!record(other, "bot").by_reaper);
        }
    }

    #[test]
    fn our_own_repositories_and_small_shares_do_not_flatter() {
        use Outcome::*;
        let own = ["us".to_string()];
        let mut all = vec![
            pull("Us/sandbox", Merged),
            pull("them/a", Merged),
            pull("them/a", Merged),
            pull("them/b", Open),
        ];
        all.extend((0..17).map(|_| pull("them/c", ClosedWithoutMerge)));
        let view = summarize(all.clone(), BTreeMap::new(), &[], &own);
        assert_eq!((view.own.merged, view.own.opened), (1, 1));
        let others = &view.others;
        assert_eq!((others.opened, others.open, others.merged), (20, 1, 2));
        assert_eq!(others.closed_without_merge, 17);
        assert_eq!(others.repositories_helped, 1);
        assert_eq!(others.merged_percent, None);
        all.push(pull("them/c", ClosedWithoutMerge));
        assert_eq!(
            summarize(all, BTreeMap::new(), &[], &own)
                .others
                .merged_percent,
            Some(10)
        );
    }

    #[test]
    fn a_repository_that_opted_out_is_counted_and_not_named() {
        let store = RegistryStore::new(
            std::env::temp_dir().join(format!("registry-{}.db", uuid::Uuid::new_v4())),
        );
        store.init().unwrap();
        // Listed under an older name of the same repository.
        store
            .assert_repository_opt_out("them/old", 7, "them", "")
            .unwrap();
        let listed = store.repository_opt_outs_with_ids().unwrap();
        let view = summarize(
            vec![pull("them/new", Outcome::Merged)],
            BTreeMap::new(),
            &listed,
            &[],
        );
        assert_eq!((view.others.merged, view.not_named), (1, 1));
        assert!(view.pull_requests.is_empty());
        store
            .revoke_repository_opt_out("them/new", 7, "them")
            .unwrap();
        let listed = store.repository_opt_outs_with_ids().unwrap();
        let view = summarize(
            vec![pull("them/new", Outcome::Merged)],
            BTreeMap::new(),
            &listed,
            &[],
        );
        assert_eq!((view.pull_requests.len(), view.not_named), (1, 0));
    }
}
