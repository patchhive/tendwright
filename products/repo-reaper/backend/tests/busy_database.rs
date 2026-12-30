//! What RepoReaper answers while all of its database connections are in use.

use repo_reaper::{db, routes::history, state::AppState};
use reqwest::StatusCode;

async fn ask_for_run() -> (StatusCode, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/runs/r1", listener.local_addr().unwrap());
    let app = history::router().with_state(AppState::new());
    tokio::spawn(async { axum::serve(listener, app).await });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let answer = client.get(url).send().await.unwrap();
    (answer.status(), answer.text().await.unwrap())
}

#[tokio::test]
async fn a_busy_database_is_not_an_empty_run() {
    let path = std::env::temp_dir().join(format!("busy-database-{}.db", std::process::id()));
    std::env::set_var("REAPER_DB_PATH", &path);
    std::env::set_var("REAPER_DB_POOL_SIZE", "1");
    db::init_db().unwrap();
    db::get_conn()
        .unwrap()
        .execute(
            "INSERT INTO repo_reaper_runs(id, started_at, status) VALUES('r1', '2026-01-01', 'done')",
            [],
        )
        .unwrap();

    let (status, body) = ask_for_run().await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(r#""id":"r1""#), "{body}");

    let held = db::get_conn().unwrap();
    let (status, body) = ask_for_run().await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    drop(held);

    let _ = std::fs::remove_file(path);
}
