//! Whole hunts, night after night, against a small stand-in for GitHub, the AI and TrustGate.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    extract::State,
    http::{Method, StatusCode, Uri},
    response::IntoResponse,
    Json, Router,
};
use patchhive_product_core::sqlite::PooledSqliteConnection;
use repo_reaper::{
    db,
    pipeline::{self, execute_run, RunRequest},
    state::{AgentConfig, AppState},
};
use serde_json::{json, Value};

const BOT: &str = "bot";

/// Issues of acme/app. The title decides what goes wrong with each.
const CASES: [&str; 9] = [
    "unfixable",
    "covered",
    "bad-review",
    "ai-down",
    "judge-down",
    "blocked",
    "gate-down",
    "rejected",
    "comments-down",
];

#[derive(Default)]
struct World {
    /// Issues by repository: number, title and body.
    issues: HashMap<String, Vec<(i64, String, String)>>,
    /// Issue, author and text. The position is the comment's id.
    comments: Vec<(String, String, String)>,
    /// Who was asked about which issue.
    asked: Vec<(&'static str, String)>,
    /// Attempts to change a comment that is not the bot's.
    trespasses: usize,
    clone_url: String,
    /// Database connections that RepoReaper can't get.
    held: Vec<PooledSqliteConnection<'static>>,
}

type Shared = Arc<Mutex<World>>;

/// All that the program logs.
static LOG: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct Log;

impl std::io::Write for Log {
    fn write(&mut self, text: &[u8]) -> std::io::Result<usize> {
        LOG.lock().unwrap().write(text)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn all_free_connections() -> Vec<PooledSqliteConnection<'static>> {
    std::iter::from_fn(|| db::get_conn().ok()).collect()
}

async fn until(done: impl Fn() -> bool) {
    let wait = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), wait)
        .await
        .unwrap();
}

impl World {
    fn comment(&mut self, issue: &str, author: &str, text: &str) {
        let comment = (issue.into(), author.into(), text.into());
        self.comments.push(comment);
    }
    fn by_bot(&self, issue: &str) -> Vec<&str> {
        let ours = self.comments.iter();
        let ours = ours.filter(|(on, author, _)| on == issue && author == BOT);
        ours.map(|(_, _, text)| text.as_str()).collect()
    }
    fn patches_asked(&self, title: &str) -> usize {
        let asked = self.asked.iter();
        asked
            .filter(|(role, about)| *role == "reaper" && about == title)
            .count()
    }
}

fn comment_json(id: usize, (_, author, text): &(String, String, String)) -> Value {
    json!({ "id": id, "user": { "login": author }, "body": text })
}

fn patch(line: &str) -> String {
    format!("diff --git a/app.txt b/app.txt\n--- a/app.txt\n+++ b/app.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+{line}\n three\n")
}

fn ai(world: &mut World, body: &Value) -> Result<Value, StatusCode> {
    let text = |index: usize| body["messages"][index]["content"].as_str().unwrap();
    let (system, prompt) = (text(0), text(1));
    let answer = if system.contains("triaging") {
        let issues: Vec<Value> =
            serde_json::from_str(prompt.trim_start_matches("Score:\n")).unwrap();
        for issue in &issues {
            let title = issue["title"].as_str().unwrap().to_string();
            world.asked.push(("scout", title));
        }
        let scores = issues
            .iter()
            .map(|issue| json!({ "id": issue["id"], "score": 90, "reason": "clear" }));
        scores.collect()
    } else {
        let title = prompt
            .lines()
            .next()
            .unwrap()
            .trim_start_matches("Issue: ")
            .to_string();
        let role = match system {
            _ if system.contains("Software architect") => "judge",
            _ if system.contains("code reviewer") => "smith",
            _ => "reaper",
        };
        world.asked.push((role, title.clone()));
        match (role, title.as_str()) {
            ("judge", "judge-down") | ("reaper", "ai-down") => return Err(StatusCode::BAD_GATEWAY),
            ("judge", _) => json!(["app.txt"]),
            ("smith", _) => json!({
                "approved": title != "rejected", "confidence": 95, "feedback": "ok",
                "improved_patch": (title == "bad-review").then_some("not a patch"),
            }),
            (_, "unfixable" | "judge-down") => json!({
                "explanation": "no idea", "files_changed": [], "patch": null, "confidence": 5,
            }),
            _ => json!({
                "explanation": "fix", "files_changed": ["app.txt"], "patch": patch(&title), "confidence": 95,
            }),
        }
    };
    Ok(
        json!({ "choices": [{ "finish_reason": "stop", "message": { "content": answer.to_string() } }] }),
    )
}

async fn answer(
    State(shared): State<Shared>,
    method: Method,
    uri: Uri,
    body: String,
) -> Result<Json<Value>, StatusCode> {
    let world = &mut *shared.lock().unwrap();
    let body: Value = serde_json::from_str(&body).unwrap_or_default();
    let path = uri.path();
    match path {
        "/search/repositories" => {
            let found = json!([{ "full_name": "acme/quiet", "open_issues_count": 1 }]);
            return Ok(Json(json!({ "items": found })));
        }
        "/user" => return Ok(Json(json!({ "login": BOT }))),
        "/ai/chat/completions" => return ai(world, &body).map(Json),
        "/gate/review" => {
            let diff = body["diff"].as_str().unwrap();
            if diff.contains("gate-down") {
                return Err(StatusCode::SERVICE_UNAVAILABLE);
            }
            let verdict = if diff.contains("+fixable") {
                "safe"
            } else {
                "block"
            };
            let review =
                json!({ "id": "1", "recommendation": verdict, "risk_score": 90, "summary": "no" });
            return Ok(Json(review));
        }
        _ => {}
    }
    let parts: Vec<&str> = path.trim_start_matches("/repos/").splitn(3, '/').collect();
    let repo = format!("{}/{}", parts[0], parts[1]);
    let rest = parts.get(2).copied().unwrap_or_default();
    if let Some(id) = rest.strip_prefix("issues/comments/") {
        let id: usize = id.parse().unwrap();
        if world.comments[id].1 != BOT {
            world.trespasses += 1;
            return Err(StatusCode::FORBIDDEN);
        }
        world.comments[id].2 = body["body"].as_str().unwrap().into();
        return Ok(Json(json!({ "id": id })));
    }
    if let Some((number, part)) = rest
        .strip_prefix("issues/")
        .and_then(|rest| rest.split_once('/'))
    {
        let issue = format!("{repo}#{number}");
        let title = &world.issues[&repo][number.parse::<usize>().unwrap() - 1].1;
        return Ok(Json(match (part, method == Method::POST) {
            ("timeline", _) if title == "covered" => json!([{ "source": { "issue": {
                "number": 42, "title": "human fix", "state": "open",
                "html_url": "https://github.com/acme/app/pull/42", "pull_request": {},
            } } }]),
            // The last question before the start of the attempt is saved.
            ("timeline", _) if title == "full-at-start" => {
                world.held = all_free_connections();
                json!([])
            }
            ("timeline", _) => json!([]),
            (_, true) => {
                world.comment(&issue, BOT, body["body"].as_str().unwrap());
                json!({ "id": world.comments.len() - 1 })
            }
            _ if title == "comments-down" => return Err(StatusCode::BAD_GATEWAY),
            _ => {
                let page = uri
                    .query()
                    .unwrap_or_default()
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("page="));
                let page: usize = page.map_or(1, |page| page.parse().unwrap());
                let comments = world
                    .comments
                    .iter()
                    .enumerate()
                    .filter(|(_, comment)| comment.0 == issue);
                let comments = comments.map(|(id, comment)| comment_json(id, comment));
                comments.skip((page - 1) * 100).take(100).collect()
            }
        }));
    }
    Ok(Json(match rest {
        "issues" => world.issues[&repo]
            .iter()
            .map(|(number, title, body)| {
                json!({
                    "id": number, "number": number, "title": title, "body": body,
                    "html_url": format!("https://github.com/{repo}/issues/{number}"),
                })
            })
            .collect(),
        "" | "forks" => json!({
            "full_name": repo.replace("acme/", "bot/"), "default_branch": "main", "clone_url": world.clone_url,
        }),
        "pulls" if method == Method::POST => {
            world.held = all_free_connections();
            assert!(!world.held.is_empty());
            let world = shared.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(1)).await;
                world.lock().unwrap().held.clear();
            });
            json!({ "number": 7, "html_url": format!("https://github.com/{repo}/pull/7") })
        }
        "pulls" | "branches" => json!([]),
        "merge-upstream" => json!({}),
        _ if rest.starts_with("compare/") => json!({ "ahead_by": 0 }),
        _ => return Err(StatusCode::NOT_FOUND),
    }))
}

fn request(mode: &str, repo: &str) -> RunRequest {
    let request = json!({
        "target_repo": repo, "target_selection_mode": mode, "retry_count": 0, "concurrency": 9,
        "max_issues": 30,
    });
    serde_json::from_value(request).unwrap()
}

struct Night {
    folder: PathBuf,
    state: AppState,
    world: Shared,
}

impl Night {
    /// What a nightly schedule does. Returns what the run's history says.
    async fn hunt(&self, repo: &str) -> String {
        let (tx, mut rx) = tokio::sync::mpsc::channel(256);
        let drain = tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let run = execute_run(self.state.clone(), request("direct", repo), tx).await;
        drain.await.unwrap();
        let conn = db::get_conn().unwrap();
        let sql =
            "SELECT GROUP_CONCAT(message, char(10)) FROM repo_reaper_run_artifacts WHERE run_id=?1";
        conn.query_row(sql, [run.unwrap().run_id], |row| row.get(0))
            .unwrap()
    }

    /// What the Run button and HiveCore do. Returns what the page gets to show.
    async fn press_run(&self, mode: &str, repo: &str) -> String {
        let answer = pipeline::run(State(self.state.clone()), Json(request(mode, repo))).await;
        let body = axum::body::to_bytes(answer.into_response().into_body(), usize::MAX).await;
        String::from_utf8(body.unwrap().to_vec()).unwrap()
    }

    fn world(&self) -> std::sync::MutexGuard<'_, World> {
        self.world.lock().unwrap()
    }
}

fn agent(role: &str, address: &str) -> (String, AgentConfig) {
    let agent = json!({
        "id": role, "name": role, "role": role, "provider": "custom", "model": "test",
        "base_url": format!("{address}/ai"), "api_key": "test", "bot_token": null, "bot_user": null,
    });
    (role.into(), serde_json::from_value(agent).unwrap())
}

async fn start() -> Night {
    let folder = std::env::temp_dir().join(format!("repo-reaper-hunts-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(folder.join("app")).unwrap();
    std::fs::write(folder.join("app/app.txt"), "one\ntwo\nthree\n").unwrap();
    for args in [
        "init --quiet --initial-branch=main",
        "add --all",
        "-c user.name=test -c user.email=test@example.com commit --quiet --message seed",
    ] {
        let git = Command::new("git")
            .args(args.split(' '))
            .current_dir(folder.join("app"))
            .status();
        assert!(git.unwrap().success());
    }

    let issue = |(index, title): (usize, &&str)| {
        (index as i64 + 1, title.to_string(), "It breaks".to_string())
    };
    let world = Shared::new(Mutex::new(World {
        issues: HashMap::from([
            (
                "acme/app".into(),
                CASES.iter().enumerate().map(issue).collect(),
            ),
            (
                "acme/quiet".into(),
                vec![(1, "unfixable".into(), "x".repeat(600))],
            ),
            (
                "acme/many".into(),
                ["unfixable"; 30].iter().enumerate().map(issue).collect(),
            ),
            ("acme/full".into(), vec![issue((0, &"full-at-start"))]),
            ("acme/open".into(), vec![issue((0, &"fixable"))]),
        ]),
        clone_url: format!("file://{}/app", folder.display()),
        ..World::default()
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let socket = listener.local_addr().unwrap();
    let address = format!("http://github.test:{}", socket.port());
    let app = Router::new().fallback(answer).with_state(world.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    for (name, value) in [
        ("PATCHHIVE_TEST_GITHUB_API_URL", address.as_str()),
        ("PATCHHIVE_TRUST_GATE_URL", &format!("{address}/gate")),
        ("PATCHHIVE_OPT_OUT_LIST", "off"),
        ("REPO_REAPER_GITHUB_TOKEN_RW", "test"),
        ("BOT_GITHUB_USER", BOT),
        ("BOT_GITHUB_EMAIL", "bot@example.com"),
        ("REAPER_DB_PATH", folder.join("test.db").to_str().unwrap()),
        ("REAPER_WORK_DIR", folder.join("work").to_str().unwrap()),
        ("REAPER_MAX_ACTIVE_WORKERS", "9"),
    ] {
        std::env::set_var(name, value);
    }
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(|| Log)
        .init();
    db::init_db().unwrap();
    let mut state = AppState::new();
    let http = reqwest::Client::builder()
        .no_proxy()
        .resolve("github.test", socket);
    state.http = http.build().unwrap();
    let team =
        ["scout", "judge", "reaper", "smith", "gatekeeper"].map(|role| agent(role, &address));
    state.agents.write().await.extend(team);
    Night {
        folder,
        state,
        world,
    }
}

/// One test, because the settings are read once per process.
#[tokio::test(flavor = "multi_thread", worker_threads = 12)]
async fn hunts() {
    let night = start().await;
    nightly_hunts_do_not_repeat_themselves(&night).await;
    a_busy_database_loses_nothing(&night).await;
    std::fs::remove_dir_all(night.folder).unwrap();
}

async fn nightly_hunts_do_not_repeat_themselves(night: &Night) {
    // An issue from before: a long discussion, a stranger who copied our marker, and the comments
    // that two older versions left behind.
    let unfixable = "acme/app#1";
    let old =
        |run: &str| format!("<!-- patchhive:repo-reaper:{unfixable}:{run}:attempt -->\nold {run}");
    let copied = [
        old("run-9"),
        format!("<!-- patchhive:repo-reaper:{unfixable} -->\nmine"),
    ];
    {
        let mut world = night.world();
        (0..120).for_each(|_| world.comment(unfixable, "reporter", "me too"));
        world.comment(unfixable, BOT, &old("outcome:run-1"));
        world.comment(unfixable, BOT, &old("run-2"));
        copied
            .iter()
            .for_each(|text| world.comment(unfixable, "stranger", text));
    }

    for _ in 0..5 {
        night.hunt("acme/app").await;
    }

    // How often the AI was asked for a patch, and what the only comment says in the end.
    let expected = [
        ("unfixable", 1, "could not produce a concrete patch"),
        ("covered", 0, "existing open pull request"),
        ("bad-review", 1, "could not be applied"),
        ("ai-down", 5, "held"),
        ("judge-down", 5, "could not produce a concrete patch"),
        ("blocked", 1, "trust_gate_blocked"),
        ("gate-down", 5, "trust_gate_unavailable"),
        ("rejected", 1, "smith_rejected"),
        ("comments-down", 5, ""),
    ];
    let mut wrong = BTreeMap::new();
    for (index, (title, patches, says)) in expected.into_iter().enumerate() {
        let world = night.world();
        let mut ours = world.by_bot(&format!("acme/app#{}", index + 1));
        if title == "unfixable" {
            assert_eq!(
                ours.remove(0),
                old("outcome:run-1"),
                "older comments stay as they are"
            );
        }
        let good = match ours.as_slice() {
            // It can't tell whether it has commented before, so it must not comment.
            [] => title == "comments-down",
            [comment] => comment.contains(says) && title != "comments-down",
            _ => false,
        };
        if !good || world.patches_asked(title) != patches {
            let last = ours
                .last()
                .map(|text| text.lines().skip(2).collect::<Vec<_>>());
            wrong.insert(
                title,
                (world.patches_asked(title), ours.len(), format!("{last:?}")),
            );
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    {
        let world = night.world();
        assert_eq!(world.trespasses, 0);
        let theirs = world
            .comments
            .iter()
            .filter(|(_, author, _)| author == "stranger");
        assert!(theirs.map(|(_, _, text)| text).eq(&copied));
    }

    // A quiet night costs nothing, and the run's history says why nothing was done.
    let quiet = "acme/quiet";
    let asked = || night.world().asked.len();
    night.hunt(quiet).await;
    let before = asked();
    let history = night.hunt(quiet).await;
    assert_eq!(asked(), before, "nothing changed, so no AI may be asked");
    assert!(
        history.contains("acme/quiet/issues/1. RepoReaper could not fix"),
        "{history}"
    );

    let shown = night.press_run("discovery", "").await;
    assert_eq!(
        asked(),
        before,
        "looking everywhere is no reason to try again"
    );
    assert!(shown.contains("run RepoReaper on acme/quiet"), "{shown}");
    night.press_run("direct", quiet).await;
    assert!(
        asked() > before,
        "a run aimed at the repository tries again"
    );

    // Whatever a person does to the issue ends the wait, once.
    let patches = || night.world().patches_asked("unfixable");
    let mut so_far = patches();
    let changes: [fn(&mut World); 4] = [
        |world| world.comment("acme/quiet#1", "reporter", "It needs an empty file"),
        |world| world.comments.last_mut().unwrap().2.push_str(" and Linux"),
        // Past the 500 characters that the AI gets to see.
        |world| world.issues.get_mut("acme/quiet").unwrap()[0].2.push('!'),
        |_| {
            // Long ago, and still in the same order.
            let sql = "UPDATE repo_reaper_issue_attempts SET finished_at='2000' || substr(finished_at, 5)";
            db::get_conn().unwrap().execute(sql, []).unwrap();
        },
    ];
    for (index, change) in changes.into_iter().enumerate() {
        change(&mut night.world());
        night.hunt(quiet).await;
        night.hunt(quiet).await;
        so_far += 1;
        assert_eq!(patches(), so_far, "change {index}");
    }
    assert_eq!(night.world().by_bot("acme/quiet#1").len(), 1);
}

async fn a_busy_database_loses_nothing(night: &Night) {
    let count = |sql: &str| -> i64 {
        let conn = db::get_conn().unwrap();
        conn.query_row(sql, [], |row| row.get(0)).unwrap()
    };

    // One connection for nine workers: 120 attempts are paid for, and each is saved once.
    let paid = night.world().patches_asked("unfixable");
    let mut held = all_free_connections();
    held.pop();
    for _ in 0..4 {
        night.press_run("direct", "acme/many").await;
    }
    drop(held);
    let attempts = "SELECT COUNT(*) FROM repo_reaper_issue_attempts WHERE repo='acme/many'";
    assert_eq!(night.world().patches_asked("unfixable") - paid, 120);
    assert_eq!(count(attempts), 120);
    assert_eq!(count(&format!("{attempts} AND status='running'")), 0);
    for kind in ["attempt.started", "attempt.finished"] {
        let events = format!(
            "SELECT COUNT(*) FROM repo_reaper_run_artifacts AS event JOIN repo_reaper_issue_attempts
             ON attempt_id=repo_reaper_issue_attempts.id WHERE repo='acme/many' AND kind='{kind}'"
        );
        assert_eq!(count(&events), 120, "{kind}");
    }

    // No connection becomes free: no attempt, no comment and no AI, and an unreadable policy
    // still refuses.
    let ((), shown) = tokio::join!(
        async {
            until(|| !night.world().held.is_empty()).await;
            let refusal = db::github_write_refusal("acme/full").await.unwrap();
            assert!(refusal.contains("Could not read"), "{refusal}");
            let lost = "could not save an attempt on acme/full#1, so it is not made";
            until(|| String::from_utf8_lossy(&LOG.lock().unwrap()).contains(lost)).await;
            night.world().held.clear();
        },
        night.press_run("direct", "acme/full"),
    );
    assert!(shown.contains("so it is not made"), "{shown}");
    let asked = night.world().asked.clone();
    let about = asked.iter().filter(|(_, about)| about == "full-at-start");
    assert_eq!(about.map(|(role, _)| *role).collect::<Vec<_>>(), ["scout"]);
    assert!(night.world().by_bot("acme/full#1").is_empty());
    let attempts = "SELECT COUNT(*) FROM repo_reaper_issue_attempts WHERE repo='acme/full'";
    assert_eq!(count(attempts), 0);

    // All connections are in use when the pull request opens.
    night.press_run("direct", "acme/open").await;
    let pull = db::tracked_pull_request("acme/open", 7).await.unwrap();
    assert!(pull.is_some_and(|pull| pull.accepts_follow_up()));
    let fixed = "SELECT COUNT(*) FROM repo_reaper_issue_attempts
        WHERE repo='acme/open' AND status='fixed' AND pr_number=7";
    assert_eq!(count(fixed), 1);

    // Another program is writing for longer than SQLite waits. A cost is still counted once.
    let writer = db::get_conn().unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let work = || db::update_perf("busy", "", "", "", "fixed", 1.0);
    let release = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        writer.execute_batch("COMMIT").unwrap();
    };
    let (saved, ()) = tokio::join!(db::save("a cost", work), release);
    saved.unwrap();
    let cost = "SELECT CAST(total_cost_usd AS INTEGER) FROM repo_reaper_agent_performance WHERE agent_name='busy'";
    assert_eq!(count(cost), 1);
}
