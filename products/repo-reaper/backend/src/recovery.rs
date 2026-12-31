//! Work that was cut off: a pull request whose reply never came, or a run that a restart ended.
//!
//! Before RepoReaper pushes, it writes down which pull request it is about to open. Whatever
//! happens then, someone can ask GitHub later whether that pull request exists.

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, OptionalExtension, TransactionBehavior::Immediate};
use serde_json::{json, Value};

use crate::{
    db::{get_conn, RunStatus},
    ending,
    github::{gh_delete_branch, gh_get},
};

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS repo_reaper_publications (
    attempt_id TEXT PRIMARY KEY, run_id TEXT NOT NULL, repo TEXT NOT NULL,
    bot TEXT NOT NULL, branch TEXT NOT NULL, reservation_id TEXT,
    started_at TEXT NOT NULL,
    -- 1 once nobody works on it anymore, so that the loop below finds out what happened.
    lost INTEGER NOT NULL DEFAULT 0,
    not_found INTEGER NOT NULL DEFAULT 0, next_look TEXT NOT NULL DEFAULT ''
);";

/// GitHub is asked again for this long. After that, a person has to look.
const GIVE_UP_AFTER_DAYS: i64 = 7;
const STOPPED: &str = "RepoReaper stopped while it worked on this issue.";

/// The end of a run that opened a pull request, or did not: nobody knows yet.
pub const UNCERTAIN: &str = "uncertain";

/// Returned when GitHub's reply was lost and GitHub cannot say what became of the request.
#[derive(Debug)]
pub struct NobodyKnows(pub String);

impl std::fmt::Display for NobodyKnows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what =
            "GitHub did not say whether it opened the pull request. RepoReaper keeps asking.";
        write!(f, "{what} {}", self.0)
    }
}

impl std::error::Error for NobodyKnows {}

/// A pull request that is about to be opened.
#[derive(Clone, Debug)]
pub struct Publication {
    pub attempt_id: String,
    pub run_id: String,
    pub repo: String,
    pub bot: String,
    pub branch: String,
    pub reservation_id: Option<String>,
    pub started_at: DateTime<Utc>,
}

pub fn begin(publication: &Publication) -> Result<()> {
    get_conn()?.execute(
        "INSERT INTO repo_reaper_publications(attempt_id,run_id,repo,bot,branch,reservation_id,started_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![
            publication.attempt_id,
            publication.run_id,
            publication.repo,
            publication.bot,
            publication.branch,
            publication.reservation_id,
            publication.started_at.to_rfc3339(),
        ],
    )?;
    Ok(())
}

/// It is known what became of it, and that is saved.
pub fn settle(attempt_id: &str) -> Result<()> {
    get_conn()?.execute(
        "DELETE FROM repo_reaper_publications WHERE attempt_id=?1",
        [attempt_id],
    )?;
    Ok(())
}

/// Leave it to the loop.
pub fn lose(attempt_id: &str) -> Result<()> {
    get_conn()?.execute(
        "UPDATE repo_reaper_publications SET lost=1 WHERE attempt_id=?1",
        [attempt_id],
    )?;
    Ok(())
}

pub fn is_uncertain(run_id: &str) -> Result<bool> {
    Ok(get_conn()?.query_row(
        "SELECT EXISTS(SELECT 1 FROM repo_reaper_publications WHERE run_id=?1)",
        [run_id],
        |row| row.get(0),
    )?)
}

/// The pull request that came of it, whatever its state is by now.
pub async fn find_pull(
    http: &reqwest::Client,
    publication: &Publication,
    token: Option<&str>,
) -> Result<Option<Value>> {
    let head = format!("{}:{}", publication.bot, publication.branch);
    let path = format!("/repos/{}/pulls", publication.repo);
    let found = gh_get(http, &path, &[("state", "all"), ("head", &head)], token).await?;
    let Some(pulls) = found.as_array() else {
        anyhow::bail!("GitHub did not answer with a list of pull requests");
    };
    // An older one from the same branch belongs to an earlier attempt. Clocks may differ a bit.
    let earliest = publication.started_at - Duration::minutes(5);
    let ours = pulls.iter().filter(|pull| {
        let created = pull["created_at"].as_str().unwrap_or_default();
        let opened_since =
            DateTime::parse_from_rfc3339(created).is_ok_and(|created| created >= earliest);
        pull["head"]["ref"] == publication.branch.as_str() && opened_since
    });
    Ok(ours.max_by_key(|pull| pull["number"].as_i64()).cloned())
}

/// GitHub refused to open the pull request, or its reply was lost. Which of the two?
pub async fn find_after_error(
    http: &reqwest::Client,
    publication: &Publication,
    token: Option<&str>,
    error: &anyhow::Error,
) -> Result<Option<Value>, NobodyKnows> {
    // With a 4xx, GitHub says that it did nothing. Otherwise it may still be at it.
    let refused = error.to_string().contains("/pulls -> 4");
    let waits: &[u64] = if refused { &[0] } else { &[0, 2, 4] };
    for seconds in waits {
        tokio::time::sleep(std::time::Duration::from_secs(*seconds)).await;
        match find_pull(http, publication, token).await {
            Ok(None) => {}
            Ok(found) => return Ok(found),
            Err(_) if refused => return Ok(None),
            Err(asked) => return Err(NobodyKnows(format!("{error:#}. Then: {asked:#}"))),
        }
    }
    Ok(None)
}

/// Delete the branch that was pushed for nothing. The next attempt would take it for work that
/// is already under way. If any open pull request uses it, deleting it would close that one.
pub async fn discard_branch(
    http: &reqwest::Client,
    publication: &Publication,
    token: Option<&str>,
) {
    let Publication {
        repo, branch, bot, ..
    } = publication;
    let head = format!("{bot}:{branch}");
    let path = format!("/repos/{repo}/pulls");
    let users = gh_get(http, &path, &[("state", "open"), ("head", &head)], token).await;
    if users.is_ok_and(|users| users.as_array().is_some_and(Vec::is_empty)) {
        gh_delete_branch(http, repo, branch, Some(bot), token).await;
    }
}

/// At startup nothing is running, whatever the database says.
pub fn after_restart() -> Result<Vec<String>> {
    let mut conn = get_conn()?;
    let tx = conn.transaction_with_behavior(Immediate)?;
    let now = Utc::now().to_rfc3339();
    tx.execute("UPDATE repo_reaper_publications SET lost=1", [])?;
    tx.execute(
        "UPDATE repo_reaper_issue_attempts SET status='error', error_msg=?1, finished_at=?2
         WHERE status='running'",
        params![STOPPED, now],
    )?;
    let runs: Vec<String> = tx
        .prepare(
            "SELECT id FROM repo_reaper_runs WHERE status='running'
             OR (operation_id IS NOT NULL AND ending_json IS NULL)",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    tx.execute(
        "UPDATE repo_reaper_runs SET status='crashed', finished_at=?1 WHERE status='running'",
        [now],
    )?;
    tx.commit()?;
    drop(conn);
    for run in &runs {
        end_run(run, false)?;
    }
    Ok(runs)
}

/// Write down how a run ended after all, from what its attempts came to. `retry` is whether
/// a run that failed may be tried again. One that was interrupted always may.
fn end_run(run_id: &str, retry: bool) -> Result<()> {
    if is_uncertain(run_id)? {
        return Ok(());
    }
    let conn = get_conn()?;
    let Some((status, ended)) = conn
        .query_row(
            "SELECT status, finished_at IS NOT NULL FROM repo_reaper_runs WHERE id=?1",
            [run_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
        )
        .optional()?
    else {
        return Ok(());
    };
    if !ended {
        return Ok(()); // Its own end is still to come, and will count this attempt.
    }
    let (fixed, attempted, cost): (i64, i64, f64) = conn.query_row(
        "SELECT COALESCE(SUM(status='fixed'), 0), COUNT(*), COALESCE(SUM(cost_usd), 0)
         FROM repo_reaper_issue_attempts WHERE run_id=?1",
        [run_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let unfixed = ending::read_unfixed(&conn, run_id)?;
    let crashed = status == "crashed";
    let (saved, said) = match fixed {
        0 if crashed => ("crashed", "interrupted"),
        0 => (status.as_str(), status.as_str()),
        _ if fixed == attempted => (RunStatus::Done.as_str(), RunStatus::Done.as_str()),
        _ => (RunStatus::Partial.as_str(), RunStatus::Partial.as_str()),
    };
    let reason = match unfixed.reason {
        reason if reason.is_empty() && fixed == 0 => {
            "RepoReaper stopped before it worked on an issue.".into()
        }
        reason => reason,
    };
    let mut end = json!({
        "status": said, "reason": reason, "run_id": run_id,
        // No pull request came of it, so trying again cannot make a second one.
        "retry": fixed == 0 && (crashed || retry),
        "total_fixed": fixed, "total_attempted": attempted,
    });
    if !crashed {
        end["cost"] = json!(cost); // After a crash, nobody knows what the last calls cost.
    }
    conn.execute(
        "UPDATE repo_reaper_runs SET status=?1, total_fixed=?2, total_attempted=?3, ending_json=?4
         WHERE id=?5",
        params![saved, fixed, attempted, end.to_string(), run_id],
    )?;
    Ok(())
}

/// A time that cannot be read is a long time ago, so that the search ends.
fn started(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text).map_or(DateTime::UNIX_EPOCH, |time| time.to_utc())
}

fn lost(now: DateTime<Utc>) -> Result<Vec<Publication>> {
    let conn = get_conn()?;
    let mut rows = conn.prepare(
        "SELECT attempt_id,run_id,repo,bot,branch,reservation_id,started_at
         FROM repo_reaper_publications WHERE lost=1 AND next_look<=?1 ORDER BY started_at LIMIT 25",
    )?;
    let rows = rows.query_map([now.to_rfc3339()], |row| {
        Ok(Publication {
            attempt_id: row.get(0)?,
            run_id: row.get(1)?,
            repo: row.get(2)?,
            bot: row.get(3)?,
            branch: row.get(4)?,
            reservation_id: row.get(5)?,
            started_at: started(&row.get::<_, String>(6)?),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The pull request exists. Save everything that an undisturbed attempt would have saved.
pub fn adopt(publication: &Publication, pull: &Value) -> Result<()> {
    let number = pull["number"].as_i64().unwrap_or_default();
    let url = pull_url(&publication.repo, pull);
    let now = Utc::now().to_rfc3339();
    let mut conn = get_conn()?;
    let tx = conn.transaction_with_behavior(Immediate)?;
    tx.execute(
        "INSERT OR IGNORE INTO repo_reaper_pr_tracking(pr_number,repo,run_id,opened_at,state)
         VALUES(?1,?2,?3,?4,'open')",
        params![number, publication.repo, publication.run_id, now],
    )?;
    tx.execute(
        "UPDATE repo_reaper_issue_attempts SET status='fixed', pr_url=?1, pr_number=?2,
         finished_at=COALESCE(finished_at, ?3), error_msg=NULL, skip_reason=NULL WHERE id=?4",
        params![url, number, now, publication.attempt_id],
    )?;
    if let Some(reservation) = &publication.reservation_id {
        crate::db::record_pr_reservation_commit_pending_in(&tx, reservation, &url)?;
    }
    tx.execute(
        "DELETE FROM repo_reaper_publications WHERE attempt_id=?1",
        [&publication.attempt_id],
    )?;
    tx.commit()?;
    drop(conn);
    end_run(&publication.run_id, false)
}

pub fn pull_url(repo: &str, pull: &Value) -> String {
    match pull["html_url"].as_str().unwrap_or_default().trim() {
        "" => format!("https://github.com/{repo}/pull/{}", pull["number"]),
        url => url.to_string(),
    }
}

/// Stop following a publication, and say on its attempt why there is no pull request.
fn close(publication: &Publication, why: &str) -> Result<()> {
    let mut conn = get_conn()?;
    let tx = conn.transaction_with_behavior(Immediate)?;
    tx.execute(
        "UPDATE repo_reaper_issue_attempts SET error_msg=?1 WHERE id=?2 AND status='error'",
        params![why, publication.attempt_id],
    )?;
    tx.execute(
        "DELETE FROM repo_reaper_publications WHERE attempt_id=?1",
        [&publication.attempt_id],
    )?;
    tx.commit()?;
    drop(conn);
    end_run(&publication.run_id, true)
}

/// Look at every lost publication that is due.
pub async fn look(http: &reqwest::Client) -> Result<()> {
    for publication in lost(Utc::now())? {
        if let Err(error) = resolve(http, &publication).await {
            let Publication { repo, branch, .. } = &publication;
            tracing::warn!(
                repo,
                branch,
                "still not known if a pull request was opened: {error:#}"
            );
            if Utc::now() - publication.started_at > Duration::days(GIVE_UP_AFTER_DAYS) {
                give_up(&publication, &error)?;
            } else {
                wait(&publication, false)?;
            }
        }
    }
    Ok(())
}

async fn resolve(http: &reqwest::Client, publication: &Publication) -> Result<()> {
    if let Some(pull) = find_pull(http, publication, None).await? {
        return adopt(publication, &pull);
    }
    // GitHub may have been about to open it. Believe it only the second time.
    if wait(publication, true)? < 2 {
        return Ok(());
    }
    if let Some(reservation) = &publication.reservation_id {
        let reason = "GitHub has no pull request for this reservation.";
        let released =
            patchhive_product_core::hivecore_policy::release_pr_slot(http, reservation, reason);
        match released.await {
            // It ran out, or someone freed it by hand.
            Err(error) if error.to_string().contains("cannot be released from status") => {}
            released => drop(released?),
        }
    }
    discard_branch(http, publication, None).await;
    close(publication, "GitHub has no pull request from this attempt.")
}

/// Look again later: in half a minute at first, and in an hour at most. Returns how often
/// GitHub said that there is no such pull request.
fn wait(publication: &Publication, not_found: bool) -> Result<i64> {
    let age = Utc::now() - publication.started_at;
    let pause = (age / 4).clamp(Duration::seconds(20), Duration::hours(1));
    Ok(get_conn()?.query_row(
        "UPDATE repo_reaper_publications SET not_found=not_found+?1, next_look=?2
         WHERE attempt_id=?3 RETURNING not_found",
        params![
            i64::from(not_found),
            (Utc::now() + pause).to_rfc3339(),
            publication.attempt_id
        ],
        |row| row.get(0),
    )?)
}

fn give_up(publication: &Publication, error: &anyhow::Error) -> Result<()> {
    let Publication { repo, branch, .. } = publication;
    let why = format!("RepoReaper could not find out if {repo} has a pull request from `{branch}`. Look for it on GitHub. {error:#}");
    tracing::error!("{why}");
    close(publication, &why)?;
    get_conn()?.execute(
        "UPDATE repo_reaper_runs SET ending_json=json_set(ending_json, '$.status', ?1, '$.retry', json('false'))
         WHERE id=?2 AND ending_json IS NOT NULL",
        params![UNCERTAIN, publication.run_id],
    )?;
    Ok(())
}

pub async fn start_loop(http: reqwest::Client) {
    loop {
        if let Err(error) = look(&http).await {
            tracing::error!("could not look for lost pull requests: {error:#}");
        }
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
    }
}
