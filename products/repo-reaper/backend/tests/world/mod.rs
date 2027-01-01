//! A small stand-in for GitHub, the AI, TrustGate and RepoMemory, and a RepoReaper to hunt there.
#![allow(dead_code)] // Each test program uses its own part.

use std::{
    collections::HashMap,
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
use patchhive_product_core::{
    emergency_stop::{self, StopOrder},
    sqlite::PooledSqliteConnection,
};
use repo_reaper::{
    db,
    pipeline::{self, execute_run, RunRequest},
    state::{AgentConfig, AppState},
};
use serde_json::{json, Value};

pub const BOT: &str = "bot";

/// Issues of acme/app. The title decides what goes wrong with each.
pub const CASES: [&str; 9] = [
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
pub struct World {
    /// Issues by repository: number, title and body.
    pub issues: HashMap<String, Vec<(i64, String, String)>>,
    /// Issue, author and text. The position is the comment's id.
    pub comments: Vec<(String, String, String)>,
    /// Who was asked about which issue.
    pub asked: Vec<(&'static str, String)>,
    /// Attempts to change a comment that is not the bot's.
    pub trespasses: usize,
    pub forks: usize,
    /// Pull requests that were opened, as they were asked for.
    pub pulls: Vec<Value>,
    /// What becomes of a new pull request: nothing special, `lost` when GitHub opens it and then
    /// fails, or `failed` when GitHub only fails.
    pub on_pull: &'static str,
    /// What GitHub answers when asked for a list of pull requests: `known`, `down`, or an empty list.
    /// `dies` becomes `down` once a pull request is opened.
    pub list: &'static str,
    /// The repository that the bot's fork with the plain name came from, when it is another one.
    pub parent: &'static str,
    /// The fork that already has the bot's branch, or `down` when GitHub does not say.
    pub branch_on: &'static str,
    /// Branches that RepoReaper deleted.
    pub deleted: Vec<String>,
    /// What GitHub says about every pull request: `open`, `closed`, or nothing.
    pub pull_state: &'static str,
    /// What RepoMemory says: nothing, `lesson` for a guardrail that blocks, or `down`.
    pub memory: &'static str,
    /// RepoMemory goes down once the AI is asked for a patch.
    pub memory_dies_after: &'static str,
    pub gate_down: bool,
    /// The repository that the bot does not administer.
    pub foreign: &'static str,
    pub clone_url: String,
    /// The AI keeps its answer back while this is the role and how often it was asked.
    pub pause: Option<(&'static str, usize)>,
    /// An emergency stop that comes right after the branch was pushed.
    pub stop_after_push: Option<StopOrder>,
    /// Database connections that RepoReaper can't get.
    pub held: Vec<PooledSqliteConnection<'static>>,
}

pub type Shared = Arc<Mutex<World>>;

/// All that the program logs.
pub static LOG: Mutex<Vec<u8>> = Mutex::new(Vec::new());

pub struct Log;

impl std::io::Write for Log {
    fn write(&mut self, text: &[u8]) -> std::io::Result<usize> {
        LOG.lock().unwrap().write(text)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn all_free_connections() -> Vec<PooledSqliteConnection<'static>> {
    std::iter::from_fn(|| db::get_conn().ok()).collect()
}

pub async fn until(done: impl Fn() -> bool) {
    let wait = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    if tokio::time::timeout(Duration::from_secs(60), wait)
        .await
        .is_err()
    {
        let log = LOG.lock().unwrap();
        panic!(
            "waited too long. The log says:\n{}",
            String::from_utf8_lossy(&log)
        );
    }
}

impl World {
    pub fn comment(&mut self, issue: &str, author: &str, text: &str) {
        let comment = (issue.into(), author.into(), text.into());
        self.comments.push(comment);
    }
    pub fn by_bot(&self, issue: &str) -> Vec<&str> {
        let ours = self.comments.iter();
        let ours = ours.filter(|(on, author, _)| on == issue && author == BOT);
        ours.map(|(_, _, text)| text.as_str()).collect()
    }
    pub fn patches_asked(&self, title: &str) -> usize {
        let asked = self.asked.iter();
        asked
            .filter(|(role, about)| *role == "reaper" && about == title)
            .count()
    }
}

pub fn comment_json(id: usize, (_, author, text): &(String, String, String)) -> Value {
    json!({ "id": id, "user": { "login": author }, "body": text })
}

pub fn patch(line: &str) -> String {
    format!("diff --git a/app.txt b/app.txt\n--- a/app.txt\n+++ b/app.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+{line}\n three\n")
}

pub fn ai(world: &mut World, body: &Value) -> Result<Value, StatusCode> {
    let text = |index: usize| body["messages"][index]["content"].as_str().unwrap();
    let (system, prompt) = (text(0), text(1));
    let answer = if system.contains("triaging") {
        let issues: Vec<Value> =
            serde_json::from_str(prompt.trim_start_matches("Score:\n")).unwrap();
        for issue in &issues {
            let title = issue["title"].as_str().unwrap().to_string();
            world.asked.push(("scout", title));
            if world.memory_dies_after == "scout" {
                world.memory = "down";
            }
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
        if role == world.memory_dies_after {
            world.memory = "down";
        }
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

pub async fn answer(
    State(shared): State<Shared>,
    method: Method,
    uri: Uri,
    body: String,
) -> Result<Json<Value>, StatusCode> {
    if uri.path() == "/ai/chat/completions" {
        let body = serde_json::from_str(&body).unwrap();
        let (answer, asked) = {
            let world = &mut *shared.lock().unwrap();
            let answer = ai(world, &body);
            let role = world.asked.last().unwrap().0;
            let times = world.asked.iter().filter(|(who, _)| *who == role).count();
            (answer, Some((role, times)))
        };
        while shared.lock().unwrap().pause == asked {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        return answer.map(Json);
    }
    let world = &mut *shared.lock().unwrap();
    let body: Value = serde_json::from_str(&body).unwrap_or_default();
    let path = uri.path();
    match path {
        "/search/repositories" => {
            let found = json!([{ "full_name": "acme/quiet", "open_issues_count": 1 }]);
            return Ok(Json(json!({ "items": found })));
        }
        "/user" => return Ok(Json(json!({ "login": BOT }))),
        "/memory/context" => {
            return match world.memory {
                "down" => Err(StatusCode::BAD_GATEWAY),
                "lesson" if body["repo"] != "patchhive/sample" => Ok(Json(json!({
                    "guardrails": [{ "severity": "block", "title": "Lesson", "instruction": "Never" }],
                }))),
                _ => Err(StatusCode::NOT_FOUND),
            }
        }
        "/gate/review" if world.gate_down => return Err(StatusCode::SERVICE_UNAVAILABLE),
        "/gate/review" if body["dry_run"] == true => {
            return Ok(Json(json!({
                "id": "0", "recommendation": "safe", "risk_score": 0, "summary": "ok",
            })));
        }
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
        // A pull request has comments too, and no title here.
        let index = number.parse::<usize>().unwrap() - 1;
        let title = world.issues[&repo].get(index).map_or("", |it| &it.1);
        return Ok(Json(match (part, method == Method::POST) {
            ("timeline", _) if title == "covered" => json!([{ "source": { "issue": {
                "number": 42, "title": "human fix", "state": "open",
                "html_url": "https://github.com/acme/app/pull/42", "pull_request": {},
            } } }]),
            ("timeline", _) if title == "elsewhere" => json!([{ "source": { "issue": {
                "number": 42, "title": "mentions it", "state": "closed",
                "html_url": "https://github.com/acme/other/pull/42",
                "pull_request": { "url": "https://api.github.com/repos/acme/other/pulls/42" },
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
    let pushed = || {
        let folder = world.clone_url.trim_start_matches("file://");
        let refs = std::path::Path::new(folder).join(".git/refs/heads/reaper");
        refs.is_dir()
    };
    if rest.is_empty() && world.stop_after_push.is_some() && pushed() {
        assert!(emergency_stop::apply(
            &world.stop_after_push.take().unwrap()
        ));
    }
    world.forks += usize::from(rest == "forks" && method == Method::POST);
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
        "forks" if !world.parent.is_empty() => {
            json!({ "full_name": format!("{}-1", repo.replace("acme/", "bot/")) })
        }
        "git/ref/heads/reaper/issue-1" if world.branch_on == "down" => {
            return Err(StatusCode::BAD_GATEWAY)
        }
        "git/ref/heads/reaper/issue-1" if world.branch_on == repo => json!({}),
        "" | "forks" => json!({
            "parent": { "full_name": (!world.parent.is_empty()).then_some(world.parent) },
            "full_name": repo.replace("acme/", "bot/"), "default_branch": "main", "clone_url": world.clone_url,
            "permissions": { "admin": repo != world.foreign, "push": true },
        }),
        "pulls" if method == Method::POST && world.on_pull == "failed" => {
            return Err(StatusCode::BAD_GATEWAY)
        }
        "pulls" if method == Method::POST && repo != "acme/open" => {
            world.pulls.push(body);
            if world.list == "dies" {
                world.list = "down";
            }
            if world.on_pull == "lost" {
                return Err(StatusCode::BAD_GATEWAY);
            }
            let number = world.pulls.len();
            json!({ "number": number, "html_url": format!("https://github.com/{repo}/pull/{number}") })
        }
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
        _ if rest.ends_with("/reviews") => json!([]),
        _ if rest.starts_with("pulls/") && !world.pull_state.is_empty() => json!({
            "state": world.pull_state, "merged": false, "title": "", "html_url": "", "draft": true,
            "head": { "sha": "", "ref": "reaper/follow-up" }, "base": { "ref": "" }, "user": { "login": BOT },
        }),
        "pulls" if world.list == "down" => return Err(StatusCode::BAD_GATEWAY),
        "pulls" if world.list == "known" => {
            let pulls = world.pulls.iter().enumerate().map(|(index, pull)| {
                let branch = pull["head"].as_str().unwrap().split_once(':').unwrap().1;
                json!({ "number": index + 1, "created_at": "2999-01-01T00:00:00Z", "head": { "ref": branch } })
            });
            pulls.collect()
        }
        "pulls" => json!([]),
        _ if method == Method::DELETE => {
            world.deleted.push(rest.replace("git/refs/heads/", ""));
            json!({})
        }
        "merge-upstream" => json!({}),
        _ if rest.starts_with("compare/") => json!({ "ahead_by": 0 }),
        _ => return Err(StatusCode::NOT_FOUND),
    }))
}

/// The fork keeps the branch of an earlier pull request for the same issue.
pub fn forget_pushed_branches(night: &Night) {
    let script = "git for-each-ref --format='delete %(refname)' refs/heads | grep -v main | git update-ref --stdin";
    let app = night.folder.join("app");
    let done = Command::new("sh")
        .args(["-c", script])
        .current_dir(app)
        .status();
    assert!(done.unwrap().success());
}

pub fn request(mode: &str, repo: &str) -> RunRequest {
    let request = json!({
        "target_repo": repo, "target_selection_mode": mode, "retry_count": 0, "concurrency": 9,
        "max_issues": 30,
    });
    serde_json::from_value(request).unwrap()
}

pub struct Night {
    pub address: String,
    pub folder: PathBuf,
    pub state: AppState,
    pub world: Shared,
}

impl Night {
    /// What a nightly schedule does. Returns what the run's history says.
    pub async fn hunt(&self, repo: &str) -> String {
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
    pub async fn press_run(&self, mode: &str, repo: &str) -> String {
        let answer = pipeline::run(
            State(self.state.clone()),
            Default::default(),
            Json(request(mode, repo)),
        )
        .await;
        let body = axum::body::to_bytes(answer.into_response().into_body(), usize::MAX).await;
        String::from_utf8(body.unwrap().to_vec()).unwrap()
    }

    /// A Dry Stalk, which reads and scores but never writes.
    pub async fn press_dry_run(&self, repo: &str) -> String {
        let request = Json(request("direct", repo));
        let answer = pipeline::dry_run(State(self.state.clone()), Default::default(), request);
        let body = answer.await.into_response().into_body();
        let body = axum::body::to_bytes(body, usize::MAX).await;
        String::from_utf8(body.unwrap().to_vec()).unwrap()
    }

    pub fn world(&self) -> std::sync::MutexGuard<'_, World> {
        self.world.lock().unwrap()
    }
}

pub fn agent(role: &str, address: &str) -> (String, AgentConfig) {
    let agent = json!({
        "id": role, "name": role, "role": role, "provider": "custom", "model": "test",
        "base_url": format!("{address}/ai"), "api_key": "test", "bot_token": null, "bot_user": null,
    });
    (role.into(), serde_json::from_value(agent).unwrap())
}

pub async fn start(with_trust_gate: bool) -> Night {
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
            (
                "duo/pair".into(),
                ["fixable"; 2].iter().enumerate().map(issue).collect(),
            ),
            ("acme/alone".into(), vec![issue((0, &"fixable"))]),
            ("acme/mention".into(), vec![issue((0, &"elsewhere"))]),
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
        ("PATCHHIVE_OPT_OUT_LIST", "off"),
        ("REPO_REAPER_GITHUB_TOKEN_RW", "test"),
        ("BOT_GITHUB_USER", BOT),
        ("BOT_GITHUB_EMAIL", "bot@example.com"),
        ("REAPER_DB_PATH", folder.join("test.db").to_str().unwrap()),
        ("REAPER_WORK_DIR", folder.join("work").to_str().unwrap()),
        ("REAPER_MAX_ACTIVE_WORKERS", "9"),
        ("REAPER_MAX_OPEN_PRS_PER_OWNER", "100"),
    ] {
        std::env::set_var(name, value);
    }
    if with_trust_gate {
        std::env::set_var("PATCHHIVE_TRUST_GATE_URL", format!("{address}/gate"));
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
        address,
        folder,
        state,
        world,
    }
}
