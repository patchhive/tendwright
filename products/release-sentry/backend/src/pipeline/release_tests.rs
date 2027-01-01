//! Whole checks against a stand-in for GitHub: one repository for each answer.

use std::collections::HashMap;

use axum::{
    extract::Query,
    http::{StatusCode, Uri},
    Json, Router,
};
use serde_json::{json, Value};

use super::analysis::build_release_readiness;
use crate::state::AppState;

const TIP: &str = "aaaaaaaaaa";
const OLDER: &str = "bbbbbbbbbb";
// "## [1.2.1] - 2027-01-01" and "## 1.2.10", as GitHub sends a file.
const CHANGELOG: &str = "IyMgWzEuMi4xXSAtIDIwMjctMDEtMDEK";
const OTHER_CHANGELOG: &str = "IyMgMS4yLjEwCg==";

#[derive(Clone)]
struct Run {
    workflow: i64,
    name: &'static str,
    sha: &'static str,
    conclusion: &'static str,
    from: &'static str,
}

fn run(workflow: i64, sha: &'static str, conclusion: &'static str) -> Run {
    Run {
        workflow,
        name: ["", "CI", "Deploy", "CI"][workflow as usize],
        sha,
        conclusion,
        from: "acme",
    }
}

/// Newest first, as GitHub lists them. Every repository has `CI` green on its newest commit,
/// unless it says otherwise.
fn runs(repo: &str) -> Vec<Run> {
    let green = run(1, TIP, "success");
    let often = |sha, count| vec![run(1, sha, "success"); count];
    match repo {
        "busy" => [often(TIP, 120), vec![run(2, TIP, "failure")]].concat(),
        "failed-before" | "removed-workflow" | "github-own-job" => [
            vec![green],
            often(OLDER, 120),
            vec![run(2, OLDER, "failure")],
        ]
        .concat(),
        "passed-since" => vec![
            green,
            run(2, OLDER, "success"),
            run(2, "cccccccccc", "failure"),
        ],
        "passed-again" => vec![green, run(1, TIP, "failure")],
        "fixed-on-tip" => vec![green, run(1, OLDER, "failure")],
        "older-green-only" => often(OLDER, 3),
        "same-name" => vec![green, run(3, TIP, "failure")],
        "fork-called-main" => vec![
            Run {
                from: "stranger",
                ..run(2, OLDER, "failure")
            },
            green,
        ],
        _ => vec![green],
    }
}

fn workflows(repo: &str) -> Value {
    let (state, path) = match repo {
        "removed-workflow" => ("deleted", ".github/workflows/deploy.yml"),
        "github-own-job" => ("active", "dynamic/dependabot/dependabot-updates"),
        _ => ("active", ".github/workflows/deploy.yml"),
    };
    json!([
        { "id": 1, "state": "active", "path": ".github/workflows/ci.yml" },
        { "id": 2, "state": state, "path": path },
    ])
}

fn labels(repo: &str) -> Value {
    let name = match repo {
        "non-critical" => "non-critical",
        "scoped-critical" => "Severity: Critical",
        _ => "bug",
    };
    json!([{ "name": name }])
}

fn run_json((index, run): (usize, &Run)) -> Value {
    json!({
        "id": 1000 - index, "run_number": 1000 - index, "name": run.name, "workflow_id": run.workflow,
        "event": if run.from == "acme" { "push" } else { "pull_request" }, "head_branch": "main", "head_sha": run.sha, "conclusion": run.conclusion,
        "html_url": "https://github.test/run", "head_repository": { "full_name": format!("{}/repo", run.from) },
    })
}

async fn answer(
    uri: Uri,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let path = uri.path().strip_prefix("/repos/acme/").unwrap_or_default();
    let (repo, rest) = path.split_once('/').unwrap_or((path, ""));
    let rest = rest.replace("%2E", ".");
    let file = |content: &str| json!({ "encoding": "base64", "content": content });
    let number = |key: &str| query.get(key).and_then(|value| value.parse().ok());
    let listed = |workflow: Option<i64>| {
        let (size, page) = (number("per_page").unwrap(), number("page").unwrap());
        let all = runs(repo);
        let found = all.iter().enumerate().filter(|(_, run)| {
            workflow.is_none_or(|id| run.workflow == id)
                && query.get("head_sha").is_none_or(|sha| run.sha == sha)
        });
        let found = found.skip(size * (page - 1)).take(size).map(run_json);
        json!({ "workflow_runs": found.collect::<Vec<_>>() })
    };
    Ok(Json(match rest.as_str() {
        "" => json!({ "full_name": "acme/repo", "default_branch": "main" }),
        "releases" => json!([{ "tag_name": "v1.2.0" }]),
        "tags" => json!([{ "name": "v1.2.0", "commit": { "sha": OLDER } }]),
        "commits" => json!([{ "sha": TIP }]),
        "issues" => json!([{ "number": 1, "title": "Crash", "labels": labels(repo) }]),
        "actions/workflows" if repo == "unreadable" => return Err(StatusCode::FORBIDDEN),
        "actions/workflows" => json!({ "workflows": workflows(repo) }),
        "actions/runs" => listed(None),
        "actions/workflows/2/runs" => listed(Some(2)),
        "contents/CHANGELOG.md" if repo == "other-version" => file(OTHER_CHANGELOG),
        "contents/CHANGELOG.md" => file(CHANGELOG),
        "contents/Cargo.toml" | "contents/.github/workflows/ci.yml" => file(""),
        _ => return Err(StatusCode::NOT_FOUND),
    }))
}

/// One test, because the address of GitHub is read once per process.
#[tokio::test]
async fn each_repository_gets_the_right_answer_before_its_release() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().fallback(answer);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    std::env::set_var(
        patchhive_product_core::github_api::TEST_GITHUB_API_URL,
        format!("http://github.test:{}", address.port()),
    );
    let http = reqwest::Client::builder()
        .no_proxy()
        .resolve("github.test", address);
    let state = AppState {
        http: http.build().unwrap(),
    };

    let mut wrong = Vec::new();
    for (repo, expected) in [
        ("healthy", "ready"),
        ("busy", "hold: ci-health block"),
        ("failed-before", "hold: ci-health block"),
        ("passed-since", "ready"),
        ("passed-again", "ready"),
        ("fixed-on-tip", "ready"),
        ("older-green-only", "watch: ci-health warn"),
        ("same-name", "hold: ci-health block"),
        ("removed-workflow", "ready"),
        ("github-own-job", "ready"),
        ("fork-called-main", "ready"),
        ("unreadable", "watch: ci-health warn"),
        ("other-version", "watch: changelog warn"),
        ("non-critical", "ready"),
        ("scoped-critical", "hold: release-blockers block"),
    ] {
        let request = json!({ "repo": format!("acme/{repo}"), "target_version": "1.2.1" });
        let request = serde_json::from_value(request).unwrap();
        let result = build_release_readiness(&state, request).await.unwrap();
        let open = result.checks.iter().filter(|check| check.status != "pass");
        let open = open.map(|check| format!("{} {}", check.key, check.status));
        let open = open.collect::<Vec<_>>().join(", ");
        let found = format!("{}: {open}", result.decision);
        if found.trim_end_matches(": ") != expected {
            wrong.push(format!("{repo}: {found}, not {expected}"));
        }
        let blocked = expected.contains("release-blockers");
        if (result.metrics.release_blockers > 0) != blocked {
            wrong.push(format!(
                "{repo}: the metrics count another number of blockers"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
