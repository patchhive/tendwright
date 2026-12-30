//! The real scan against a small GitHub stand-in, one repository per case.

use axum::{
    http::{StatusCode, Uri},
    Json, Router,
};
use serde_json::{json, Value};

use super::analysis::build_scan_result;
use crate::{github, models::compute_trend, state::AppState};

const FAIL: &str = "failure";
const PASS: &str = "success";

/// Attempt, job name, conclusion, and when it started. GitHub copies a job that was not
/// re-run into the next attempt with the same start.
type Job = (u32, &'static str, &'static str, u32);

struct Run {
    event: &'static str,
    workflow: u32,
    sha: String,
    jobs: Vec<Job>,
}

fn run(event: &'static str, sha: impl ToString, jobs: &[Job]) -> Run {
    Run {
        event,
        workflow: 1,
        sha: sha.to_string(),
        jobs: jobs.to_vec(),
    }
}

/// One run for each conclusion, all of the same commit.
fn repeated(event: &'static str, sha: &str, conclusions: &[&'static str]) -> Vec<Run> {
    let one = |conclusion: &&'static str| run(event, sha, &[(1, "test", *conclusion, 1)]);
    conclusions.iter().map(one).collect()
}

/// A repository's runs, oldest first.
fn runs(repo: &str) -> Vec<Run> {
    let flip = [(1, "test", FAIL, 1), (2, "test", PASS, 2)];
    match repo {
        "fixed-by-next-commit" => [
            repeated("push", "a", &[FAIL; 3]),
            repeated("push", "b", &[PASS; 3]),
        ]
        .into_iter()
        .flatten()
        .collect(),
        "broken-now" => (0..10)
            .map(|sha| run("push", sha, &[(1, "test", PASS, 1)]))
            .chain(repeated("push", "new", &[FAIL; 2]))
            .collect(),
        "cancelled" => repeated("push", "a", &["cancelled", "cancelled", PASS, PASS]),
        "failed-while-cancelled" => {
            let mut runs = repeated("push", "a", &[PASS, FAIL]);
            runs[1].jobs.push((1, "other", "cancelled", 1));
            runs
        }
        "waiting-or-stale" => repeated("push", "a", &["action_required", "stale", PASS]),
        "passed-on-rerun" => vec![run("pull_request", "a", &flip)],
        "passed-on-rerun-twice" => vec![
            run("pull_request", "a", &flip),
            run("pull_request", "b", &flip),
        ],
        "one-unreadable" => vec![
            run("pull_request", "unreadable", &flip),
            run("pull_request", "a", &flip),
        ],
        "all-unreadable" => vec![run("pull_request", "unreadable", &flip)],
        "moved-base" => repeated("pull_request", "a", &[FAIL, PASS]),
        "nightly-flake" => repeated("schedule", "a", &[PASS, FAIL, PASS, FAIL]),
        "nightly-broke" => repeated("schedule", "a", &[PASS, PASS, FAIL, FAIL]),
        "same-name-jobs" => vec![run(
            "push",
            "a",
            &[(1, "test", FAIL, 1), (1, "test", PASS, 2)],
        )],
        "same-name-workflows" => {
            let mut runs = repeated("push", "a", &[FAIL, PASS]);
            runs[1].workflow = 2;
            runs
        }
        // The second run is run again for another job, so its passing test is only copied.
        "copied-job" => vec![
            run("push", "a", &[(1, "test", FAIL, 1)]),
            run(
                "push",
                "a",
                &[
                    (2, "test", PASS, 2),
                    (2, "deploy", PASS, 3),
                    (1, "test", PASS, 2),
                    (1, "deploy", FAIL, 1),
                ],
            ),
        ],
        // A run that had to be approved starts at attempt 2 without a re-run.
        "approved" => vec![
            run("push", "a", &[(2, "test", FAIL, 1)]),
            run("push", "a", &[(2, "test", PASS, 1)]),
        ],
        _ => Vec::new(),
    }
}

fn run_json(id: usize, run: &Run) -> Value {
    let last = run.jobs.iter().map(|job| job.0).max().unwrap();
    let ended = |conclusion| {
        let mut jobs = run.jobs.iter().filter(|job| job.0 == last);
        jobs.any(|job| job.2 == conclusion)
    };
    let conclusion = ["cancelled", FAIL, "action_required", "stale", PASS]
        .into_iter()
        .find(|conclusion| ended(*conclusion));
    json!({
        "id": id, "run_number": id, "name": "CI", "workflow_id": run.workflow,
        "event": run.event, "head_sha": run.sha, "run_attempt": last, "conclusion": conclusion,
    })
}

async fn answer(uri: Uri) -> Result<Json<Value>, StatusCode> {
    let path = uri.path().strip_prefix("/repos/acme/").unwrap_or_default();
    let (repo, rest) = path.split_once("/actions/runs").unwrap_or_default();
    let runs = runs(repo);
    if rest.is_empty() {
        let runs = runs.iter().enumerate().rev();
        let runs = runs.map(|(index, run)| run_json(index + 1, run));
        return Ok(Json(json!({ "workflow_runs": runs.collect::<Vec<_>>() })));
    }
    let id = rest.trim_matches('/').trim_end_matches("/jobs");
    let run = &runs[id.parse::<usize>().unwrap() - 1];
    if run.sha == "unreadable" {
        return Err(StatusCode::FORBIDDEN);
    }
    // Without `filter=all`, GitHub answers with the last attempt only.
    let all = uri.query().unwrap_or_default().contains("filter=all");
    let last = run.jobs.iter().map(|job| job.0).max().unwrap();
    let jobs = run.jobs.iter().filter(|job| all || job.0 == last);
    let jobs = jobs.map(|(attempt, name, conclusion, started)| {
        json!({
            "name": name, "conclusion": conclusion, "run_attempt": attempt,
            "started_at": format!("2026-12-30T00:00:0{started}Z"),
            "runner_name": "runner", "html_url": format!("https://github.test/{id}/{attempt}"),
            "steps": [{ "name": "cargo test", "conclusion": conclusion }],
        })
    });
    Ok(Json(json!({ "jobs": jobs.collect::<Vec<_>>() })))
}

/// One test, because the address of GitHub is read once per process.
#[tokio::test]
async fn a_flake_fails_and_passes_on_the_same_code() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().fallback(answer);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    std::env::set_var(
        patchhive_product_core::github_api::TEST_GITHUB_API_URL,
        format!("http://github.test:{}", address.port()),
    );
    std::env::set_var("PATCHHIVE_GITHUB_TOKEN_RO", "test");
    let http = reqwest::Client::builder()
        .no_proxy()
        .resolve("github.test", address);
    let state = AppState {
        http: http.build().unwrap(),
    };
    let scan = |repo: &'static str| {
        let state = state.clone();
        async move {
            let repo = format!("acme/{repo}");
            let runs = github::fetch_workflow_runs(&state.http, &repo, None, 25).await?;
            build_scan_result(&state, repo, String::new(), String::new(), 25, runs).await
        }
    };

    // Status, failures, passes and rerun hits of the `cargo test` step.
    let mut wrong = Vec::new();
    for (repo, expected) in [
        ("fixed-by-next-commit", None),
        ("broken-now", None),
        ("cancelled", None),
        ("failed-while-cancelled", None),
        ("waiting-or-stale", None),
        ("moved-base", None),
        ("same-name-jobs", None),
        ("same-name-workflows", None),
        ("passed-on-rerun", Some(("suspect", 1, 1, 1))),
        ("passed-on-rerun-twice", Some(("quarantine", 2, 2, 2))),
        ("nightly-flake", Some(("quarantine", 2, 2, 0))),
        ("nightly-broke", Some(("suspect", 2, 2, 0))),
        ("copied-job", Some(("suspect", 1, 1, 0))),
        ("approved", Some(("suspect", 1, 1, 0))),
        ("one-unreadable", Some(("suspect", 1, 1, 1))),
    ] {
        let found = match scan(repo).await {
            Ok(result) => {
                let test = |key: &str| key.contains(":test:");
                let signal = result.signals.iter().find(|signal| test(&signal.key));
                signal.map(|signal| {
                    let counts = (signal.failure_count, signal.success_count);
                    (signal.status.clone(), counts.0, counts.1, signal.rerun_hits)
                })
            }
            Err(error) => Some((error.to_string(), 0, 0, 0)),
        };
        let expected = expected.map(|(status, a, b, c)| (status.to_string(), a, b, c));
        if found != expected {
            wrong.push(format!("{repo}: {found:?}, not {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    let partial = scan("one-unreadable").await.unwrap();
    assert_eq!(partial.warnings.len(), 1);
    assert!(
        partial.summary.contains("incomplete"),
        "{}",
        partial.summary
    );
    assert!(scan("all-unreadable").await.is_err());

    // A signal that only the other scan could have found is not "cleared".
    let now = scan("fixed-by-next-commit").await.unwrap();
    let mut before = scan("passed-on-rerun").await.unwrap();
    assert_eq!(
        compute_trend(&now, Some(&before)).unwrap().status,
        "improving"
    );
    assert!(compute_trend(&partial, Some(&before)).is_none());
    before.same_code = false;
    assert!(compute_trend(&now, Some(&before)).is_none());
}
