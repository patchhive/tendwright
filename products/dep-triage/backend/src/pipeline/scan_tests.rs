//! The real scan against a small GitHub stand-in, one repository per case.

use axum::{
    http::{StatusCode, Uri},
    Json, Router,
};
use serde_json::{json, Value};

use super::{scoring::build_scan_result, utils::triage_key};
use crate::{
    models::{DependencyTriageItem, TriageScanResult},
    state::AppState,
};

/// The ecosystem GitHub puts on an alert, the package, and what the fixing PR changes.
const ALERTS: [(&str, &str, &str); 9] = [
    ("pip", "requests", "requirements.txt"),
    ("rust", "tokio", "Cargo.lock"),
    ("go", "golang.org/x/net", "go.mod"),
    ("rubygems", "rack", "Gemfile.lock"),
    ("npm", "@babel/traverse", "package-lock.json"),
    ("maven", "org.yaml:snakeyaml", "build.gradle"),
    (
        "actions",
        "tj-actions/changed-files",
        ".github/workflows/ci.yml",
    ),
    ("erlang", "hackney", "mix.lock"),
    ("composer", "twig/twig", "composer.lock"),
];
const LOOKALIKES: [&str; 4] = ["@one/pkg", "one-pkg", "one.pkg", "one_pkg"];

fn bump(number: usize, package: &str) -> Value {
    json!({ "number": number, "title": format!("Bump {package} from 1.0.0 to 1.0.1") })
}

fn alert(number: usize, ecosystem: &str, package: &str) -> Value {
    json!({
        "number": number,
        "security_vulnerability": {
            "severity": "critical", "package": { "ecosystem": ecosystem, "name": package },
        },
    })
}

async fn answer(uri: Uri) -> Result<Json<Value>, StatusCode> {
    let path = uri.path().strip_prefix("/repos/acme/");
    let (repo, rest) = path
        .and_then(|path| path.split_once('/'))
        .unwrap_or_default();
    let known = ALERTS.iter().find(|(ecosystem, ..)| *ecosystem == repo);
    let file = match (repo, known) {
        ("project-file", _) => "src/App.csproj",
        (_, Some((_, _, file))) => file,
        _ => "package.json",
    };
    Ok(Json(match (rest, repo, known) {
        (path, ..) if path.ends_with("/files") => json!([{ "filename": file }]),
        ("pulls", "lookalikes", _) => {
            json!([
                bump(1, LOOKALIKES[0]),
                bump(2, LOOKALIKES[1]),
                bump(3, LOOKALIKES[2]),
                bump(4, LOOKALIKES[3])
            ])
        }
        ("dependabot/alerts", "lookalikes", _) => json!([alert(9, "npm", LOOKALIKES[0])]),
        ("pulls", _, Some((_, package, _))) => json!([bump(1, package)]),
        ("dependabot/alerts", _, Some((ecosystem, package, _))) => {
            json!([alert(9, ecosystem, package)])
        }
        ("pulls", ..) => json!([bump(1, "left-pad")]),
        ("dependabot/alerts", "unreadable", _) => return Err(StatusCode::FORBIDDEN),
        ("dependabot/alerts", ..) => json!([]),
        _ => return Err(StatusCode::NOT_FOUND),
    }))
}

fn only_item(scan: &TriageScanResult) -> &DependencyTriageItem {
    assert_eq!(scan.items.len(), 1, "{}: {:#?}", scan.repo, scan.items);
    &scan.items[0]
}

#[test]
fn names_are_compared_the_way_their_registry_compares_them() {
    for (ecosystem, left, right, same) in [
        ("python", "Ruamel.Yaml", "ruamel-yaml", true),
        ("cargo", "serde_json", "serde-json", true),
        ("nuget", "Newtonsoft.Json", "newtonsoft.json", true),
        ("npm", "JSONStream", "jsonstream", false),
        ("gomod", "golang.org/x/net", "golang-org-x-net", false),
    ] {
        let equal = triage_key(ecosystem, left) == triage_key(ecosystem, right);
        assert_eq!(equal, same, "{ecosystem}: {left} and {right}");
    }
}

/// One test, because the address of GitHub is read once per process.
#[tokio::test]
async fn alerts_meet_the_pull_requests_that_fix_them() {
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
    let scan = |repo: &'static str, include_alerts| {
        let state = state.clone();
        async move {
            build_scan_result(&state, &format!("acme/{repo}"), 25, include_alerts)
                .await
                .unwrap()
        }
    };

    for (ecosystem, ..) in ALERTS {
        let result = scan(ecosystem, true).await;
        let item = only_item(&result);
        assert_eq!(item.source, "pull request + alert", "{ecosystem}");
        assert_eq!(item.recommendation, "update_now", "{ecosystem}");
    }

    let result = scan("lookalikes", true).await;
    let mut keys = result
        .items
        .iter()
        .map(|item| item.key.as_str())
        .collect::<Vec<_>>();
    keys.sort();
    assert_eq!(
        keys,
        ["npm:@one/pkg", "npm:one-pkg", "npm:one.pkg", "npm:one_pkg"]
    );
    let urgent = result
        .items
        .iter()
        .filter(|item| item.recommendation == "update_now");
    assert_eq!(
        urgent.map(|item| item.key.as_str()).collect::<Vec<_>>(),
        ["npm:@one/pkg"]
    );

    let quiet = scan("quiet", true).await;
    assert!(only_item(&quiet).summary.contains("safe defer"));
    for (repo, include_alerts) in [
        ("unreadable", true),
        ("quiet", false),
        ("project-file", true),
    ] {
        let result = scan(repo, include_alerts).await;
        assert_eq!(
            only_item(&result).recommendation,
            "ignore_for_now",
            "{repo}"
        );
        assert!(
            !json!(result).to_string().contains("safe"),
            "{repo}: {result:#?}"
        );
    }
}
