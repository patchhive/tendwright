#![cfg(feature = "suite")]
//! A product that cannot read its saved runs says so, and never answers with an empty list or a
//! zero (#72). The same contract holds for every product.

use axum::{body::Body, http::Request, Router};
use patchhive_product_core::history::{HISTORY_UNAVAILABLE, UNREADABLE_ROWS_HEADER};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const KEY: &str = "unreadable-history";

struct Product {
    name: &'static str,
    /// The start of its settings' names.
    env: &'static str,
    router: fn() -> Router,
    table: &'static str,
    /// A column that must hold a number or JSON, so that a word in it makes the row unreadable.
    column: &'static str,
    /// Where `/health` counts the runs.
    count: &'static str,
    overview: bool,
}

const PRODUCTS: [Product; 11] = [
    product(
        "dep-triage",
        "DEP_TRIAGE",
        dep_triage::router,
        "dep_triage_scans",
        "tracked_items",
        "/scan_count",
    ),
    product(
        "flake-sting",
        "FLAKE_STING",
        flake_sting::router,
        "flake_scans",
        "payload",
        "/scan_count",
    ),
    product(
        "merge-keeper",
        "MERGE_KEEPER",
        merge_keeper::router,
        "merge_runs",
        "pr_number",
        "/assessment_count",
    ),
    product(
        "refactor-scout",
        "REFACTOR_SCOUT",
        refactor_scout::router,
        "refactor_scout_scans",
        "metrics_json",
        "/scan_count",
    ),
    product(
        "release-sentry",
        "RELEASE_SENTRY",
        release_sentry::router,
        "release_sentry_runs",
        "payload",
        "/run_count",
    ),
    product(
        "repo-memory",
        "REPO_MEMORY",
        repo_memory::router,
        "memory_runs",
        "summary_json",
        "/counts/runs",
    ),
    Product {
        overview: false,
        ..product(
            "repo-reaper",
            "REAPER",
            repo_reaper::router,
            "repo_reaper_runs",
            "total_fixed",
            "/lifetime_cost",
        )
    },
    product(
        "review-bee",
        "REVIEW_BEE",
        review_bee::router,
        "review_runs",
        "action_items",
        "/review_count",
    ),
    product(
        "signal-hive",
        "SIGNAL",
        signal_hive::router,
        "scans",
        "warnings_json",
        "/scan_count",
    ),
    product(
        "trust-gate",
        "TRUST",
        trust_gate::router,
        "reviews",
        "review_json",
        "/review_count",
    ),
    product(
        "vuln-triage",
        "VULN_TRIAGE",
        vuln_triage::router,
        "vuln_triage_scans",
        "payload",
        "/scan_count",
    ),
];

const fn product(
    name: &'static str,
    env: &'static str,
    router: fn() -> Router,
    table: &'static str,
    column: &'static str,
    count: &'static str,
) -> Product {
    Product {
        name,
        env,
        router,
        table,
        column,
        count,
        overview: true,
    }
}

struct Answer {
    status: u16,
    /// How many rows the answer says it leaves out.
    left_out: Option<String>,
    body: Value,
}

async fn get(router: &Router, path: &str) -> Answer {
    let request = Request::get(path)
        .header("X-API-Key", KEY)
        .body(Body::empty())
        .unwrap();
    let answer = router.clone().oneshot(request).await.unwrap();
    let header = |name| {
        answer
            .headers()
            .get(name)
            .map(|value| value.to_str().unwrap().to_string())
    };
    let (status, left_out) = (answer.status().as_u16(), header(UNREADABLE_ROWS_HEADER));
    let body = axum::body::to_bytes(answer.into_body(), usize::MAX)
        .await
        .unwrap();
    Answer {
        status,
        left_out,
        body: serde_json::from_slice(&body).unwrap_or_default(),
    }
}

/// The saved runs in an answer of `/history`, which is a list or an object with one.
fn listed(history: &Value) -> usize {
    let list = history
        .as_array()
        .or_else(|| history.as_object()?.values().next()?.as_array());
    list.unwrap_or_else(|| panic!("no list in {history}")).len()
}

fn sql(statement: &str) {
    let conn = rusqlite::Connection::open(std::env::var("PATCHHIVE_DB_PATH").unwrap()).unwrap();
    conn.busy_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    conn.execute_batch(statement)
        .unwrap_or_else(|error| panic!("{statement}: {error}"));
}

/// Save a run called `id`. Every column gets a value of its type, and `column` gets `value`.
fn save_run(product: &Product, id: &str, column: &str, value: &str) {
    let conn = rusqlite::Connection::open(std::env::var("PATCHHIVE_DB_PATH").unwrap()).unwrap();
    let mut info = conn
        .prepare(&format!("PRAGMA table_info({})", product.table))
        .unwrap();
    let columns: Vec<(String, String)> = info
        .query_map([], |row| Ok((row.get(1)?, row.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let values = columns.iter().map(|(name, kind)| match name.as_str() {
        "id" | "operation_id" => format!("'{id}'"),
        name if name == column => format!("'{value}'"),
        "payload" | "metrics_json" | "summary_json" | "review_json" => {
            format!("'{}'", saved(product.name))
        }
        name if name.ends_with("_json") => "'[]'".into(),
        name if name.ends_with("_at") => "'2026-12-31T00:00:00+00:00'".into(),
        _ if kind == "INTEGER" || kind == "REAL" => "1".into(),
        _ => "'acme/app'".into(),
    });
    let values = values.collect::<Vec<_>>().join(", ");
    let names = columns
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    conn.execute(
        &format!("INSERT INTO {} ({names}) VALUES ({values})", product.table),
        [],
    )
    .unwrap_or_else(|error| panic!("{}: {error}", product.name));
}

/// The least JSON that is a saved result of this product.
fn saved(product: &str) -> String {
    let result = match product {
        "flake-sting" => serde_json::to_string(&flake_sting::models::FlakeScanResult::default()),
        "refactor-scout" => serde_json::to_string(&refactor_scout::models::ScanMetrics::default()),
        "release-sentry" => {
            serde_json::to_string(&release_sentry::models::ReleaseReadinessResult::default())
        }
        "repo-memory" => serde_json::to_string(&repo_memory::models::IngestSummary::empty()),
        "vuln-triage" => serde_json::to_string(&vuln_triage::models::VulnScanResult::default()),
        "trust-gate" => Ok(serde_json::json!({
            "id": "a", "created_at": "", "repo": "acme/app", "ai_source": "", "summary": "",
            "recommendation": "safe", "risk_score": 1, "files": [], "findings": [], "diff": "",
            "metrics": { "files_changed": 1, "additions": 1, "deletions": 0, "tests_changed": 0,
                "risky_files": 0, "blocked_findings": 0, "warning_findings": 0 },
            "rules": trust_gate::models::RepoRuleSet::default(),
        })
        .to_string()),
        _ => Ok("{}".into()),
    };
    result.unwrap()
}

fn start() {
    let path = std::env::temp_dir().join(format!("unreadable-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    std::env::set_var("PATCHHIVE_DB_PATH", &path);
    let hash: String = Sha256::digest(KEY)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    for product in &PRODUCTS {
        std::env::set_var(format!("{}_API_KEY_HASH", product.env), &hash);
        std::env::remove_var(format!("{}_DB_PATH", product.env));
    }
    dep_triage::db::init_db().unwrap();
    flake_sting::db::init_db().unwrap();
    hive_core::db::init_db().unwrap();
    merge_keeper::db::init_db().unwrap();
    refactor_scout::db::init_db().unwrap();
    release_sentry::db::init_db().unwrap();
    repo_memory::db::init_db().unwrap();
    repo_reaper::db::init_db().unwrap();
    review_bee::db::init_db().unwrap();
    signal_hive::db::init_db().unwrap();
    trust_gate::db::init_db().unwrap();
    vuln_triage::db::init_db().unwrap();
}

#[tokio::test]
async fn no_product_takes_an_unreadable_history_for_an_empty_one() {
    start();
    for product in &PRODUCTS {
        let router = (product.router)();
        let name = product.name;
        let runs = |answer: &Answer| answer.body["runs"].as_array().map(Vec::len);
        let count = |answer: &Answer| {
            // RepoMemory keeps its counts in one object, which is null as a whole.
            let whole = answer.body.get("counts").filter(|counts| counts.is_null());
            let found = whole
                .or_else(|| answer.body.pointer(product.count))
                .cloned();
            found.unwrap_or_else(|| panic!("{name}: no count in {}", answer.body))
        };

        // Nothing saved: an empty list, and a zero that is true.
        let answer = get(&router, "/runs").await;
        assert_eq!((answer.status, runs(&answer)), (200, Some(0)), "{name}");
        assert_eq!(answer.body["unreadable_runs"], 0, "{name}");
        let answer = get(&router, "/history").await;
        assert_eq!((answer.status, listed(&answer.body)), (200, 0), "{name}");
        assert_eq!(
            count(&get(&router, "/health").await).as_f64(),
            Some(0.0),
            "{name}"
        );

        // One run that can be read, and one that cannot.
        save_run(product, "good", "", "");
        save_run(product, "bad", product.column, "x");
        let answer = get(&router, "/runs").await;
        assert_eq!((answer.status, runs(&answer)), (200, Some(1)), "{name}");
        assert_eq!(answer.body["unreadable_runs"], 1, "{name}");
        let answer = get(&router, "/history").await;
        assert_eq!((answer.status, listed(&answer.body)), (200, 1), "{name}");
        assert_eq!(answer.left_out.as_deref(), Some("1"), "{name}");
        if product.overview && name != "repo-memory" {
            let answer = get(&router, "/overview").await;
            assert_eq!(answer.left_out.as_deref(), Some("1"), "{name}");
        }

        // The table is gone: a failure with a code, and no number.
        sql(&format!("ALTER TABLE {} RENAME TO away", product.table));
        let mut paths = vec!["/runs", "/history", "/history/good"];
        paths.extend(product.overview.then_some("/overview"));
        for path in paths {
            let answer = get(&router, path).await;
            assert_eq!(answer.status, 503, "{name}{path}: {}", answer.body);
            assert_eq!(answer.body["code"], HISTORY_UNAVAILABLE, "{name}{path}");
            assert!(
                answer.body["error"]
                    .as_str()
                    .unwrap()
                    .contains("no such table"),
                "{name}{path}"
            );
        }
        let health = get(&router, "/health").await;
        assert_eq!(count(&health), Value::Null, "{name}: {}", health.body);
        assert_eq!(health.body["db_ok"], false, "{name}");

        // And back again.
        sql(&format!("ALTER TABLE away RENAME TO {}", product.table));
        let answer = get(&router, "/runs").await;
        assert_eq!((answer.status, runs(&answer)), (200, Some(1)), "{name}");
        assert_eq!(get(&router, "/health").await.body["db_ok"], true, "{name}");
    }
    hivecore_remembers_when_it_last_read_a_history().await;
}

async fn hivecore_remembers_when_it_last_read_a_history() {
    use hive_core::{db, models::*};
    std::env::set_var(
        "HIVE_CORE_API_KEY_HASH",
        std::env::var("TRUST_API_KEY_HASH").unwrap(),
    );
    hive_core::state::load_product_registry().unwrap();
    let router = hive_core::router();
    let known = get(&router, "/products").await.body["data"][0].clone();
    let mut product: ProductRuntimeItem = serde_json::from_value(known).unwrap();
    let mut poll = |time: &str, runs: Observation<RunsEvidence>| {
        product.health.runs = runs;
        product.health.checked_at = time.into();
        db::start_suite_snapshot_cycle(time, time).unwrap();
        db::complete_suite_snapshot_cycle(time, time, time, std::slice::from_ref(&product))
            .unwrap();
        let saved = db::materialized_product_run_snapshot(&product.slug)
            .unwrap()
            .unwrap();
        (
            saved.runs_observed_at,
            saved.unreadable_runs,
            saved.runs.is_failed(),
        )
    };
    let read = RunsEvidence {
        run_count: 3,
        unreadable_runs: 2,
        counts: None,
    };
    assert_eq!(poll("1", Observation::failed("no")), (None, 0, true));
    assert_eq!(
        poll("2", Observation::observed(read.clone())),
        (Some("2".into()), 2, false)
    );
    assert_eq!(
        poll("3", Observation::failed("no")),
        (Some("2".into()), 0, true)
    );
    assert_eq!(
        poll("4", Observation::failed("no")),
        (Some("2".into()), 0, true)
    );
    assert_eq!(
        poll("5", Observation::observed(read)),
        (Some("5".into()), 2, false)
    );
}
