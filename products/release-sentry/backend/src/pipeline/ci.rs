//! What GitHub Actions says about the commit that would be released.

use std::collections::HashSet;

use anyhow::Result;
use reqwest::Client;

use super::analysis::{plural, short_sha};
use crate::{
    github::{self, GitHubActionsWorkflowRun as Run},
    models::{ReleaseCheck, ReleaseEvidenceLink},
};

/// More than one, because runs from forks can come before the repository's own.
const RUNS_PER_WORKFLOW: usize = 20;

pub(super) struct CiEvidence {
    /// The newest commit of the branch or tag.
    commit: String,
    /// The latest run of each workflow for that commit. Then the latest run of each workflow
    /// that did not run for it, if that run failed.
    pub(super) runs: Vec<Run>,
}

/// A pass proves only the commit it ran on. A failure stands until its workflow runs again.
pub(super) async fn read(
    client: &Client,
    repo: &str,
    full_name: &str,
    branch: &str,
    limit: u32,
) -> Result<CiEvidence> {
    let commit = github::fetch_newest_commit(client, repo, branch).await?;
    let mut runs = github::fetch_commit_runs(client, repo, &commit).await?;
    let mut seen = HashSet::new();
    runs.retain(|run| is_own(run, full_name) && seen.insert((run.workflow_id, run.name.clone())));
    let on_commit: HashSet<i64> = runs.iter().map(|run| run.workflow_id).collect();

    // The branch's newest runs answer for most of the other workflows at once.
    let recent = github::fetch_workflow_runs(client, repo, Some(branch), limit).await?;
    for workflow in github::fetch_workflows(client, repo).await? {
        // GitHub's own jobs, such as Dependabot's, have no file and do not test the branch.
        let in_use = workflow.state == "active" && !workflow.path.starts_with("dynamic/");
        if !in_use || on_commit.contains(&workflow.id) {
            continue;
        }
        let latest = |runs: &[Run]| {
            let mut runs = runs.iter();
            runs.find(|run| run.workflow_id == workflow.id && is_own(run, full_name))
                .cloned()
        };
        let run = match latest(&recent) {
            Some(run) => Some(run),
            None => {
                let limit = RUNS_PER_WORKFLOW;
                latest(
                    &github::fetch_runs_of_workflow(client, repo, workflow.id, branch, limit)
                        .await?,
                )
            }
        };
        runs.extend(run.filter(|run| failed(&run.conclusion)));
    }
    Ok(CiEvidence { commit, runs })
}

/// A fork's branch can have the same name, and GitHub lists its pull request runs under it.
fn is_own(run: &Run, full_name: &str) -> bool {
    match &run.head_repository {
        Some(from) => from.full_name.eq_ignore_ascii_case(full_name),
        None => !run.event.starts_with("pull_request"),
    }
}

pub(super) fn failed(conclusion: &str) -> bool {
    matches!(
        conclusion,
        "failure" | "cancelled" | "timed_out" | "action_required" | "startup_failure"
    )
}

pub(super) fn check(evidence: &CiEvidence, branch: &str) -> ReleaseCheck {
    let CiEvidence { commit, runs } = evidence;
    let count = |wanted: fn(&Run) -> bool| runs.iter().filter(|run| wanted(run)).count() as u32;
    let successes = count(|run| run.conclusion == "success");
    let failures = count(|run| failed(&run.conclusion));
    let pending = count(|run| run.conclusion.trim().is_empty());
    let neutral = runs.len() as u32 - successes - failures - pending;
    let status = if failures > 0 {
        "block"
    } else if pending > 0 || successes == 0 {
        "warn"
    } else {
        "pass"
    };

    let place = format!("`{}`, the newest commit of `{branch}`", short_sha(commit));
    let mut detail = if runs.iter().any(|run| run.head_sha == *commit) {
        format!(
            "{successes} successful run{}, {failures} failed run{}, {pending} pending run{}, {neutral} skipped or neutral run{} count for {place}.",
            plural(successes),
            plural(failures),
            plural(pending),
            plural(neutral),
        )
    } else {
        format!("No GitHub Actions run was found for {place}.")
    };
    let before = runs.iter().filter(|run| run.head_sha != *commit).count() as u32;
    if before > 0 {
        detail += &format!(
            " {before} workflow{} failed on an older commit and did not run since.",
            plural(before)
        );
    }

    let mut shown = runs.iter().collect::<Vec<_>>();
    shown.sort_by_key(|run| !failed(&run.conclusion));
    let links = shown.first().map(|run| ReleaseEvidenceLink {
        label: if failures > 0 {
            "Failed workflow run".into()
        } else {
            "Latest workflow run".into()
        },
        url: run.html_url.clone(),
    });
    ReleaseCheck {
        key: "ci-health".into(),
        label: "CI Health".into(),
        status: status.into(),
        detail,
        evidence: shown.iter().take(6).map(|run| describe(run)).collect(),
        links: links.into_iter().collect(),
    }
}

fn describe(run: &Run) -> String {
    let or =
        |value: &str, missing: &str| if value.is_empty() { missing } else { value }.to_string();
    format!(
        "{} #{} · {} · {}",
        or(&run.name, "workflow"),
        run.run_number,
        or(&run.conclusion, "pending"),
        short_sha(&run.head_sha)
    )
}

#[cfg(test)]
mod tests {
    use super::{check, CiEvidence, Run};

    fn evidence(runs: &[(&str, &str)]) -> CiEvidence {
        let run = |(index, (conclusion, sha)): (usize, &(&str, &str))| Run {
            name: format!("job {index}"),
            conclusion: conclusion.to_string(),
            head_sha: sha.to_string(),
            ..Run::default()
        };
        CiEvidence {
            commit: "tip".into(),
            runs: runs.iter().enumerate().map(run).collect(),
        }
    }

    #[test]
    fn ci_detail_uses_readable_plural_words() {
        let runs = ["success", "success", "failure", "skipped"].map(|result| (result, "tip"));
        let detail = check(&evidence(&runs), "main").detail;
        assert_eq!(
            detail,
            "2 successful runs, 1 failed run, 0 pending runs, 1 skipped or neutral run count for \
             `tip`, the newest commit of `main`."
        );
    }

    #[test]
    fn a_failure_is_shown_first_and_says_when_it_is_older() {
        let mut runs = vec![("success", "tip"); 8];
        runs.push(("failure", "older"));
        let found = check(&evidence(&runs), "main");
        assert_eq!(found.status, "block");
        assert_eq!(found.evidence[0], "job 8 #0 · failure · older");
        assert!(found
            .detail
            .ends_with("1 workflow failed on an older commit and did not run since."));
    }

    #[test]
    fn a_run_that_is_not_done_needs_a_look() {
        let runs = [("success", "tip"), ("", "tip")];
        assert_eq!(check(&evidence(&runs), "main").status, "warn");
    }
}
