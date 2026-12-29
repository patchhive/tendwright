use crate::github::repo_reaper_github_token;
use anyhow::{anyhow, Result};
use patchhive_product_core::validation::TestExecutionStatus;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;
use tokio::process::Command;
use tokio::time::{timeout, Duration};

fn env_str(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}

fn env_truthy(key: &str) -> bool {
    matches!(
        env_str(key).to_ascii_lowercase().as_str(),
        "1" | "true" | "yes"
    )
}

fn test_timeout_seconds() -> u64 {
    std::env::var("REAPER_TEST_TIMEOUT_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(600)
}

async fn runcmd(args: &[&str], cwd: Option<&Path>) -> Result<Output> {
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..]);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    Ok(cmd.output().await?)
}

async fn runcmd_with_env(
    args: &[&str],
    cwd: Option<&Path>,
    envs: &[(&str, &str)],
) -> Result<Output> {
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..]);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    for (key, value) in envs {
        cmd.env(key, value);
    }
    Ok(cmd.output().await?)
}

async fn runcmd_ok(args: &[&str], cwd: Option<&Path>) -> Result<String> {
    let out = runcmd(args, cwd).await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        return Err(anyhow!("{stderr}{stdout}"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

async fn runcmd_ok_with_env(
    args: &[&str],
    cwd: Option<&Path>,
    envs: &[(&str, &str)],
) -> Result<String> {
    let out = runcmd_with_env(args, cwd, envs).await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        return Err(anyhow!("{stderr}{stdout}"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

struct AuthDirGuard(PathBuf);

impl Drop for AuthDirGuard {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!(
                path = %self.0.display(),
                "could not remove temporary GitHub credential directory: {error}"
            );
        }
    }
}

fn write_askpass_script(user: &str, token: &str) -> Result<(AuthDirGuard, PathBuf)> {
    let auth_dir = std::env::temp_dir().join(format!("repo-reaper-auth-{}", uuid::Uuid::new_v4()));
    // create_dir (not create_dir_all) — parent /tmp always exists, UUID guarantees freshness.
    // Permissions are set immediately to minimize the window before the token file is written.
    std::fs::create_dir(&auth_dir)?;
    #[cfg(unix)]
    std::fs::set_permissions(&auth_dir, std::fs::Permissions::from_mode(0o700))?;

    let script_path = auth_dir.join("git-askpass.sh");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  *Username*) printf '%s\\n' {} ;;\n  *Password*) printf '%s\\n' {} ;;\n  *) printf '\\n' ;;\nesac\n",
        shell_single_quote(user),
        shell_single_quote(token),
    );
    std::fs::write(&script_path, script)?;
    #[cfg(unix)]
    std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700))?;
    Ok((AuthDirGuard(auth_dir), script_path))
}

pub async fn git_clone(
    fork_url: &str,
    dest: &Path,
    bot_user: Option<&str>,
    bot_token: Option<&str>,
) -> Result<()> {
    let user = bot_user
        .map(|s| s.to_string())
        .unwrap_or_else(|| env_str("BOT_GITHUB_USER"));
    let token = bot_token
        .map(|s| s.to_string())
        .filter(|value| !value.trim().is_empty())
        .or_else(repo_reaper_github_token)
        .unwrap_or_default();
    let email = env_str("BOT_GITHUB_EMAIL");
    let askpass_user = if user.trim().is_empty() {
        "x-access-token"
    } else {
        user.as_str()
    };
    let (_auth_dir, askpass_path) = write_askpass_script(askpass_user, &token)?;
    let clone = runcmd_with_env(
        &[
            "git",
            "-c",
            "credential.helper=",
            "clone",
            "--depth=10",
            fork_url,
            dest.to_str().unwrap_or(""),
        ],
        None,
        &[
            ("GIT_ASKPASS", askpass_path.to_str().unwrap_or("")),
            ("GIT_TERMINAL_PROMPT", "0"),
        ],
    )
    .await;
    let out = clone?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        return Err(anyhow!("{stderr}{stdout}"));
    }

    runcmd_ok(&["git", "config", "user.name", &user], Some(dest)).await?;
    if !email.is_empty() {
        runcmd_ok(&["git", "config", "user.email", &email], Some(dest)).await?;
    }
    Ok(())
}

pub async fn git_branch(dest: &Path, branch: &str) -> Result<()> {
    runcmd_ok(&["git", "checkout", "-b", branch], Some(dest)).await?;
    Ok(())
}

/// Check out a branch that already exists on the remote.
///
/// Clones are shallow, so the branch has to be fetched explicitly before it can
/// be checked out. Used when adding a commit to a pull request that is already
/// open rather than starting a new one.
pub async fn git_checkout_remote_branch(dest: &Path, branch: &str) -> Result<()> {
    runcmd_ok(
        &["git", "fetch", "--depth=10", "origin", branch],
        Some(dest),
    )
    .await?;
    runcmd_ok(&["git", "checkout", "-B", branch, "FETCH_HEAD"], Some(dest)).await?;
    Ok(())
}

pub async fn has_changes(dest: &Path) -> Result<bool> {
    let status = runcmd_ok(&["git", "status", "--porcelain"], Some(dest)).await?;
    Ok(!status.trim().is_empty())
}

/// Stage the complete checkout state and return the exact diff that a later
/// commit will contain. This includes untracked files and binary changes, so
/// policy engines review the same bytes Git will publish.
pub async fn stage_and_read_diff(dest: &Path) -> Result<String> {
    runcmd_ok(&["git", "add", "-A"], Some(dest)).await?;
    let paths = runcmd_ok(
        &["git", "diff", "--cached", "--name-only", "-z", "HEAD"],
        Some(dest),
    )
    .await?;
    let file_count = paths.split('\0').filter(|path| !path.is_empty()).count();
    let max_files = env_usize("REAPER_MAX_PUBLISH_FILES", 100);
    if file_count > max_files {
        return Err(anyhow!(
            "refusing to publish {file_count} files; the safety limit is {max_files}"
        ));
    }

    let diff = staged_diff(dest).await?;
    let max_bytes = env_usize("REAPER_MAX_PUBLISH_DIFF_BYTES", 1_000_000);
    if diff.len() > max_bytes {
        return Err(anyhow!(
            "refusing to publish a {}-byte diff; the safety limit is {max_bytes} bytes",
            diff.len()
        ));
    }
    Ok(diff)
}

fn env_usize(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(default)
}

async fn staged_diff(dest: &Path) -> Result<String> {
    runcmd_ok(
        &[
            "git",
            "diff",
            "--cached",
            "--binary",
            "--no-ext-diff",
            "--full-index",
            "HEAD",
        ],
        Some(dest),
    )
    .await
}

pub async fn git_commit_push(
    dest: &Path,
    branch: &str,
    msg: &str,
    bot_user: Option<&str>,
    bot_token: Option<&str>,
    reviewed_diff: &str,
) -> Result<()> {
    let user = bot_user
        .map(|s| s.to_string())
        .unwrap_or_else(|| env_str("BOT_GITHUB_USER"));
    let token = bot_token
        .map(|s| s.to_string())
        .filter(|value| !value.trim().is_empty())
        .or_else(repo_reaper_github_token)
        .unwrap_or_default();
    let askpass_user = if user.trim().is_empty() {
        "x-access-token"
    } else {
        user.as_str()
    };
    let (_auth_dir, askpass_path) = write_askpass_script(askpass_user, &token)?;
    let current_diff = staged_diff(dest).await?;
    if current_diff.is_empty() {
        return Err(anyhow!("refusing to publish an empty staged diff"));
    }
    if current_diff != reviewed_diff {
        return Err(anyhow!(
            "refusing to publish because the staged diff changed after safety review"
        ));
    }
    runcmd_ok(&["git", "commit", "-m", msg], Some(dest)).await?;
    let push = runcmd_ok_with_env(
        &["git", "-c", "credential.helper=", "push", "origin", branch],
        Some(dest),
        &[
            ("GIT_ASKPASS", askpass_path.to_str().unwrap_or("")),
            ("GIT_TERMINAL_PROMPT", "0"),
        ],
    )
    .await;
    push.map(|_| ())
}

pub async fn git_reset(dest: &Path) -> Result<()> {
    runcmd_ok(&["git", "reset", "--hard", "HEAD"], Some(dest)).await?;
    runcmd_ok(&["git", "clean", "-fd"], Some(dest)).await?;
    Ok(())
}

// ── File collection ────────────────────────────────────────────────────────────

const CONTEXT_EXTS: &[&str] = &[
    ".py", ".js", ".ts", ".go", ".rs", ".java", ".cpp", ".c", ".h", ".hpp", ".rb", ".tsx", ".jsx",
    ".md", ".yaml", ".yml", ".toml", ".json", ".txt", ".ini", ".cfg", ".conf", ".cmake", ".sh",
    ".bash", ".pipe",
];
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "__pycache__",
    "dist",
    "build",
    ".venv",
    "venv",
    "target",
];

fn skip_dir(p: &Path) -> bool {
    p.components()
        .any(|c| SKIP_DIRS.contains(&c.as_os_str().to_str().unwrap_or("")))
}

fn collect_repo_structure_sync(repo_dir: &Path) -> String {
    let mut lines = Vec::new();
    visit_dir(repo_dir, repo_dir, &mut lines, CONTEXT_EXTS, 500);
    lines.join("\n")
}

pub async fn collect_repo_structure(repo_dir: &Path) -> String {
    let repo_dir = repo_dir.to_path_buf();
    tokio::task::spawn_blocking(move || collect_repo_structure_sync(&repo_dir))
        .await
        .unwrap_or_default()
}

fn visit_dir(base: &Path, dir: &Path, lines: &mut Vec<String>, exts: &[&str], limit: usize) {
    if lines.len() >= limit {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if lines.len() >= limit {
            break;
        }
        let path = entry.path();
        if skip_dir(&path) || path.is_symlink() {
            continue;
        }
        if path.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{e}"))
                .unwrap_or_default();
            if exts.contains(&ext.as_str()) {
                if let Ok(meta) = path.metadata() {
                    if let Ok(rel) = path.strip_prefix(base) {
                        lines.push(format!("{} ({} B)", rel.display(), meta.len()));
                    }
                }
            }
        } else if path.is_dir() {
            visit_dir(base, &path, lines, exts, limit);
        }
    }
}

fn confined_repo_file(repo_dir: &Path, path_str: &str) -> Option<(PathBuf, PathBuf)> {
    let repo_root = std::fs::canonicalize(repo_dir).ok()?;
    let candidate = std::fs::canonicalize(repo_dir.join(path_str)).ok()?;
    let rel = candidate.strip_prefix(&repo_root).ok()?.to_path_buf();
    if !candidate.is_file() {
        return None;
    }
    Some((candidate, rel))
}

fn collect_files_selective_sync(repo_dir: &Path, paths: &[String], max_bytes: usize) -> String {
    let mut out = Vec::new();
    let mut total = 0;
    for path_str in paths {
        let Some((path, rel)) = confined_repo_file(repo_dir, path_str) else {
            continue;
        };
        let Ok(mut content) = std::fs::read_to_string(&path) else {
            continue;
        };
        if total + content.len() > max_bytes {
            content.truncate(content.floor_char_boundary(max_bytes - total));
            content.push_str("\n...(truncated)");
        }
        out.push(format!("### {}\n```\n{content}\n```", rel.display()));
        total += content.len();
        if total >= max_bytes {
            break;
        }
    }
    out.join("\n\n")
}

pub async fn collect_files_selective(
    repo_dir: &Path,
    paths: &[String],
    max_bytes: usize,
) -> String {
    let repo_dir = repo_dir.to_path_buf();
    let paths = paths.to_vec();
    tokio::task::spawn_blocking(move || collect_files_selective_sync(&repo_dir, &paths, max_bytes))
        .await
        .unwrap_or_default()
}

fn collect_files_all_sync(repo_dir: &Path, max_bytes: usize) -> String {
    let mut files = collect_code_files(repo_dir);
    files.sort_by_key(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0));
    let mut out = Vec::new();
    let mut total = 0;
    for f in files.iter().take(14) {
        let Ok(mut content) = std::fs::read_to_string(f) else {
            continue;
        };
        if total + content.len() > max_bytes {
            content.truncate(content.floor_char_boundary(max_bytes - total));
            content.push_str("\n...(truncated)");
        }
        if let Ok(rel) = f.strip_prefix(repo_dir) {
            out.push(format!("### {}\n```\n{content}\n```", rel.display()));
        }
        total += content.len();
        if total >= max_bytes {
            break;
        }
    }
    out.join("\n\n")
}

pub async fn collect_files_all(repo_dir: &Path, max_bytes: usize) -> String {
    let repo_dir = repo_dir.to_path_buf();
    tokio::task::spawn_blocking(move || collect_files_all_sync(&repo_dir, max_bytes))
        .await
        .unwrap_or_default()
}

fn collect_code_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut result = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return result;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if skip_dir(&path) || path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            result.extend(collect_code_files(&path));
        } else if path.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{e}"))
                .unwrap_or_default();
            if CONTEXT_EXTS.contains(&ext.as_str()) {
                result.push(path);
            }
        }
    }
    result
}

fn collect_mentioned_files_sync(repo_dir: &Path, text: &str, max_files: usize) -> Vec<String> {
    let haystack = text.to_ascii_lowercase();
    let mut files = collect_code_files(repo_dir);
    files.sort_by_key(|path| path.components().count());
    let mut matches = Vec::new();

    for path in files {
        if matches.len() >= max_files {
            break;
        }
        let Some(file_name) = path.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        let stem = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        let file_name_lc = file_name.to_ascii_lowercase();
        let stem_lc = stem.to_ascii_lowercase();
        if !haystack.contains(&file_name_lc) && (stem_lc.len() < 5 || !haystack.contains(&stem_lc))
        {
            continue;
        }
        let Ok(rel) = path.strip_prefix(repo_dir) else {
            continue;
        };
        let rel = rel.display().to_string();
        if !matches.contains(&rel) {
            matches.push(rel);
        }
    }

    matches
}

pub async fn collect_mentioned_files(repo_dir: &Path, text: &str, max_files: usize) -> Vec<String> {
    let repo_dir = repo_dir.to_path_buf();
    let text = text.to_string();
    tokio::task::spawn_blocking(move || collect_mentioned_files_sync(&repo_dir, &text, max_files))
        .await
        .unwrap_or_default()
}

// ── Patch application ──────────────────────────────────────────────────────────

pub async fn apply_patch(repo_dir: &Path, patch: &str) -> (bool, String) {
    let patch_file = std::env::temp_dir().join(format!("reaper-{}.patch", uuid::Uuid::new_v4()));
    // Models often drop the final newline, which git reports as a corrupt patch.
    if std::fs::write(&patch_file, format!("{}\n", patch.trim_end_matches('\n'))).is_err() {
        return (false, "write failed".into());
    }
    let patch_path = patch_file.to_str().unwrap_or("").to_string();

    let check_error = match runcmd(&["git", "apply", "--check", &patch_path], Some(repo_dir)).await
    {
        Ok(out) if out.status.success() => None,
        Ok(out) => Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(error) => Some(error.to_string()),
    };

    let apply = runcmd(&["git", "apply", &patch_path], Some(repo_dir)).await;
    let normal_error = match apply {
        Ok(out) if out.status.success() => {
            let _ = std::fs::remove_file(&patch_file);
            return (true, String::new());
        }
        Ok(out) => String::from_utf8_lossy(&out.stderr).trim().to_string(),
        Err(error) => error.to_string(),
    };

    let three_way = runcmd(&["git", "apply", "--3way", &patch_path], Some(repo_dir)).await;
    let _ = std::fs::remove_file(&patch_file);
    match three_way {
        Ok(out) if out.status.success() => (true, String::new()),
        result => {
            // A failed three-way application can leave conflict markers or index
            // entries behind. RepoReaper works in disposable clones, so restore the
            // clean branch before an AI retry is allowed to run.
            let _ = runcmd(&["git", "reset", "--hard", "HEAD"], Some(repo_dir)).await;
            let _ = runcmd(&["git", "clean", "-fd"], Some(repo_dir)).await;
            let three_way_error = match result {
                Ok(out) => String::from_utf8_lossy(&out.stderr).trim().to_string(),
                Err(error) => error.to_string(),
            };
            let check_error = check_error.unwrap_or_else(|| "git apply --check passed".to_string());
            (
                false,
                format!(
                    "check: {check_error}; normal apply: {normal_error}; three-way apply: {three_way_error}"
                ),
            )
        }
    }
}

// ── Test runner ────────────────────────────────────────────────────────────────

pub struct TestResult {
    pub status: TestExecutionStatus,
    pub output: String,
    pub runner: String,
}

impl TestResult {
    pub fn passed(&self) -> bool {
        self.status.passed()
    }

    pub fn requires_draft(&self) -> bool {
        self.status.requires_draft()
    }
}

struct RepoTestRunner {
    runner: &'static str,
    markers: &'static [&'static str],
    image: &'static str,
    command: &'static str,
}

fn trimmed_test_output(stdout: &[u8], stderr: &[u8]) -> String {
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    );
    combined
        .chars()
        .rev()
        .take(2000)
        .collect::<String>()
        .chars()
        .rev()
        .collect()
}

fn current_user_spec() -> Option<String> {
    let uid = std::process::Command::new("id").arg("-u").output().ok()?;
    let gid = std::process::Command::new("id").arg("-g").output().ok()?;
    let uid = String::from_utf8(uid.stdout).ok()?.trim().to_string();
    let gid = String::from_utf8(gid.stdout).ok()?.trim().to_string();
    if uid.is_empty() || gid.is_empty() {
        return None;
    }
    Some(format!("{uid}:{gid}"))
}

async fn run_docker_test(repo_dir: &Path, runner: &RepoTestRunner) -> Result<TestResult> {
    let workspace = repo_dir.canonicalize()?;
    let mut cmd = Command::new("docker");
    cmd.args([
        "run",
        "--rm",
        "--network",
        "none",
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
        "--pids-limit",
        "256",
        "--memory",
        "2g",
        "--cpus",
        "2",
        "-v",
        &format!("{}:/workspace", workspace.display()),
        "-w",
        "/workspace",
    ]);
    if let Some(user) = current_user_spec() {
        cmd.args(["--user", &user]);
    }
    cmd.args([runner.image, "sh", "-lc", runner.command]);
    cmd.kill_on_drop(true);

    let timeout_seconds = test_timeout_seconds();
    let output = timeout(Duration::from_secs(timeout_seconds), cmd.output()).await;
    let output = match output {
        Ok(result) => result?,
        Err(_) => {
            return Ok(TestResult {
                status: TestExecutionStatus::Failed,
                output: format!("Sandboxed test run timed out after {timeout_seconds} seconds."),
                runner: format!("docker:{}", runner.runner),
            });
        }
    };

    Ok(TestResult {
        status: if output.status.success() {
            TestExecutionStatus::Passed
        } else {
            TestExecutionStatus::Failed
        },
        output: trimmed_test_output(&output.stdout, &output.stderr),
        runner: format!("docker:{}", runner.runner),
    })
}

async fn run_host_test(repo_dir: &Path, runner: &RepoTestRunner) -> Result<TestResult> {
    let mut parts = runner.command.split_whitespace();
    let program = parts
        .next()
        .ok_or_else(|| anyhow!("Missing host test program"))?;
    let timeout_seconds = test_timeout_seconds();
    let mut cmd = Command::new(program);
    cmd.args(parts).current_dir(repo_dir).kill_on_drop(true);
    let output = timeout(Duration::from_secs(timeout_seconds), cmd.output()).await;
    let output = match output {
        Ok(result) => result?,
        Err(_) => {
            return Ok(TestResult {
                status: TestExecutionStatus::Failed,
                output: format!("Host test run timed out after {timeout_seconds} seconds."),
                runner: format!("host:{}", runner.runner),
            });
        }
    };
    Ok(TestResult {
        status: if output.status.success() {
            TestExecutionStatus::Passed
        } else {
            TestExecutionStatus::Failed
        },
        output: trimmed_test_output(&output.stdout, &output.stderr),
        runner: format!("host:{}", runner.runner),
    })
}

/// Copy the checkout without `.git`. Tests are repository code: they must not be
/// able to change the tree, hooks, or Git config the host publishes from.
fn copy_for_tests(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if entry.file_name() == ".git" {
            continue;
        } else if kind.is_dir() {
            copy_for_tests(&source, &target)?;
        } else if kind.is_file() {
            std::fs::copy(&source, &target)?;
        } else if kind.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(&source)?, &target)?;
        }
    }
    Ok(())
}

pub async fn run_tests(repo_dir: &Path, repository_trusted: bool) -> TestResult {
    if !repository_trusted && !env_truthy("REAPER_ENABLE_UNTRUSTED_TESTS") {
        return run_tests_in(repo_dir, repository_trusted).await;
    }
    let mut name = repo_dir.file_name().unwrap_or_default().to_os_string();
    name.push("-tests");
    let test_dir = repo_dir.with_file_name(name);
    let _ = std::fs::remove_dir_all(&test_dir);
    let (from, to) = (repo_dir.to_path_buf(), test_dir.clone());
    let copied = tokio::task::spawn_blocking(move || copy_for_tests(&from, &to)).await;
    let result = match copied {
        Ok(Ok(())) => run_tests_in(&test_dir, repository_trusted).await,
        other => TestResult {
            status: TestExecutionStatus::Skipped,
            output: format!("Could not prepare the test copy: {other:?}"),
            runner: "none".into(),
        },
    };
    let _ = std::fs::remove_dir_all(&test_dir);
    result
}

async fn run_tests_in(repo_dir: &Path, repository_trusted: bool) -> TestResult {
    if !repository_trusted && !env_truthy("REAPER_ENABLE_UNTRUSTED_TESTS") {
        return TestResult {
            status: TestExecutionStatus::Disabled,
            output: "Test execution is disabled for this untrusted repository. Mark the repo trusted in HiveCore or set REAPER_ENABLE_UNTRUSTED_TESTS=true to opt in globally.".into(),
            runner: "disabled".into(),
        };
    }

    let sandbox = match env_str("REAPER_TEST_SANDBOX").to_ascii_lowercase().as_str() {
        "" | "docker" => "docker",
        "host" => "host",
        other => {
            return TestResult {
                status: TestExecutionStatus::Skipped,
                output: format!(
                    "Unknown REAPER_TEST_SANDBOX value `{other}`. Use `docker` or `host`."
                ),
                runner: "invalid".into(),
            }
        }
    };

    if sandbox == "host" && !env_truthy("REAPER_ALLOW_HOST_TESTS") {
        return TestResult {
            status: TestExecutionStatus::Disabled,
            output: "Host test execution is disabled. Use the Docker sandbox, or set REAPER_ALLOW_HOST_TESTS=true to explicitly accept host execution risk.".into(),
            runner: "host-disabled".into(),
        };
    }

    let runners: &[RepoTestRunner] = &[
        RepoTestRunner {
            runner: "pytest",
            markers: &[
                "pytest.ini",
                "pyproject.toml",
                "requirements.txt",
                "setup.py",
            ],
            image: "python:3.12-alpine",
            command: "pytest --tb=short -q",
        },
        RepoTestRunner {
            runner: "python",
            markers: &["pyproject.toml", "requirements.txt", "setup.py"],
            image: "python:3.12-alpine",
            command: "python -m pytest -q",
        },
        RepoTestRunner {
            runner: "cargo",
            markers: &["Cargo.toml"],
            image: "rust:1.87-bookworm",
            command: "cargo test --quiet",
        },
        RepoTestRunner {
            runner: "go",
            markers: &["go.mod"],
            image: "golang:1.24-bookworm",
            command: "go test ./...",
        },
        RepoTestRunner {
            runner: "npm",
            markers: &["package.json"],
            image: "node:20-bookworm",
            command: "npm test -- --watchAll=false",
        },
    ];

    let mut attempted_runner = None;
    let mut last_error = None;
    for runner in runners {
        if !runner.markers.is_empty()
            && !runner
                .markers
                .iter()
                .any(|marker| repo_dir.join(marker).exists())
        {
            continue;
        }
        attempted_runner = Some(runner.runner);
        let result = match sandbox {
            "docker" => run_docker_test(repo_dir, runner).await,
            "host" => run_host_test(repo_dir, runner).await,
            _ => unreachable!(),
        };
        match result {
            Ok(result) => return result,
            Err(error) => last_error = Some(error.to_string()),
        }
    }

    if let Some(runner) = attempted_runner {
        return TestResult {
            status: TestExecutionStatus::Skipped,
            output: last_error.unwrap_or_else(|| {
                format!("Found `{runner}` test runner, but could not execute it.")
            }),
            runner: format!("{sandbox}:{runner}"),
        };
    }

    let output = if sandbox == "docker" {
        "No supported test runner was found, or Docker was unavailable for the detected runner."
    } else {
        "No supported test runner was found — skipped"
    };
    TestResult {
        status: TestExecutionStatus::Skipped,
        output: output.into(),
        runner: "none".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        apply_patch, collect_files_selective_sync, run_tests, stage_and_read_diff, staged_diff,
    };
    use patchhive_product_core::validation::TestExecutionStatus;
    use std::{env, fs, process::Command};
    use tokio::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::const_new(());

    fn restore_env_var(key: &str, value: Option<String>) {
        if let Some(value) = value {
            env::set_var(key, value);
        } else {
            env::remove_var(key);
        }
    }

    fn git(root: &std::path::Path, args: &[&str]) -> std::process::Output {
        Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .expect("run git")
    }

    /// The sandbox may write anywhere in the folder it is given. The host commits and
    /// pushes from the checkout, so nothing a test writes may land there.
    #[cfg(unix)]
    #[tokio::test]
    async fn sandboxed_tests_cannot_touch_the_checkout_the_host_publishes_from() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let _guard = ENV_LOCK.lock().await;
        let base = std::env::temp_dir().join(format!("repo-reaper-box-{}", uuid::Uuid::new_v4()));
        let (root, bin) = (base.join("app-1"), base.join("bin"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&bin).unwrap();
        assert!(git(&root, &["init", "-q"]).status.success());
        fs::write(root.join("package.json"), r#"{"scripts":{"test":"x"}}"#).unwrap();
        symlink("package.json", root.join("link")).unwrap();
        let docker = bin.join("docker");
        fs::write(
            &docker,
            "#!/bin/sh\nfor a; do case $a in *:/workspace) d=${a%:/workspace};; esac; done\n\
             test -f \"$d/package.json\" && test -L \"$d/link\" || exit 9\n\
             mkdir -p \"$d/.git/hooks\"; echo x > \"$d/.git/hooks/pre-push\"; echo x > \"$d/planted\"\n",
        )
        .unwrap();
        fs::set_permissions(&docker, fs::Permissions::from_mode(0o755)).unwrap();
        let path = env::var("PATH").ok();
        let combined = format!("{}:{}", bin.display(), path.clone().unwrap_or_default());
        env::set_var("PATH", combined);
        let result = run_tests(&root, true).await;
        restore_env_var("PATH", path);

        assert_eq!(
            result.status,
            TestExecutionStatus::Passed,
            "{}",
            result.output
        );
        assert!(!root.join(".git/hooks/pre-push").exists());
        assert!(!root.join("planted").exists());
        assert_eq!(
            fs::read_dir(&base).unwrap().count(),
            2,
            "the copy is removed"
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn prompts_never_follow_symlinks_out_of_the_repository() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("repo-reaper-link-{}", uuid::Uuid::new_v4()));
        let root = base.join("repo");
        fs::create_dir_all(&root).unwrap();
        fs::write(base.join("host.txt"), "host secret").unwrap();
        fs::write(root.join("a.txt"), "é".repeat(50)).unwrap();
        symlink("../host.txt", root.join("notes.txt")).unwrap();
        symlink(".", root.join("loop-a")).unwrap();
        symlink(".", root.join("loop-b")).unwrap();
        let text = super::collect_files_all_sync(&root, 31);
        assert!(text.contains("é") && text.contains("truncated"), "{text}");
        assert!(!text.contains("host secret"));
        fs::remove_dir_all(base).unwrap();
    }

    #[tokio::test]
    async fn apply_patch_uses_three_way_fallback_for_context_drift() {
        let root = std::env::temp_dir().join(format!("repo-reaper-apply-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).expect("create repo root");
        assert!(git(&root, &["init", "-q"]).status.success());
        assert!(git(&root, &["config", "user.email", "reaper@example.test"])
            .status
            .success());
        assert!(git(&root, &["config", "user.name", "RepoReaper Test"])
            .status
            .success());
        fs::write(
            root.join("sample.txt"),
            "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n",
        )
        .expect("write base");
        assert!(git(&root, &["add", "sample.txt"]).status.success());
        assert!(git(&root, &["commit", "-qm", "base"]).status.success());

        fs::write(
            root.join("sample.txt"),
            "one\ntwo\nthree\nfour\nfive\nSIX\nseven\neight\nnine\nten\n",
        )
        .expect("write patch state");
        let patch = String::from_utf8(git(&root, &["diff", "--binary"]).stdout)
            .expect("patch should be utf8");
        assert!(git(&root, &["reset", "--hard", "HEAD"]).status.success());

        fs::write(
            root.join("sample.txt"),
            "one\ntwo\nTHREE\nfour\nfive\nsix\nseven\neight\nnine\nten\n",
        )
        .expect("write drift");
        assert!(git(&root, &["add", "sample.txt"]).status.success());
        assert!(git(&root, &["commit", "-qm", "context drift"])
            .status
            .success());

        let (applied, error) = apply_patch(&root, &patch).await;
        let contents = fs::read_to_string(root.join("sample.txt")).expect("read result");

        assert!(applied, "three-way fallback failed: {error}");
        assert_eq!(
            contents,
            "one\ntwo\nTHREE\nfour\nfive\nSIX\nseven\neight\nnine\nten\n"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn staged_diff_includes_untracked_files_and_detects_later_staging() {
        let root = std::env::temp_dir().join(format!(
            "repo-reaper-reviewed-diff-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root).expect("create repo root");
        assert!(git(&root, &["init", "-q"]).status.success());
        assert!(git(&root, &["config", "user.email", "reaper@example.test"])
            .status
            .success());
        assert!(git(&root, &["config", "user.name", "RepoReaper Test"])
            .status
            .success());
        fs::write(root.join("tracked.txt"), "before\n").expect("write base");
        assert!(git(&root, &["add", "tracked.txt"]).status.success());
        assert!(git(&root, &["commit", "-qm", "base"]).status.success());

        fs::write(root.join("tracked.txt"), "after\n").expect("update tracked");
        fs::write(root.join("generated.txt"), "test output\n").expect("write untracked");
        let reviewed = stage_and_read_diff(&root).await.expect("stage final diff");
        assert!(reviewed.contains("tracked.txt"));
        assert!(reviewed.contains("generated.txt"));

        fs::write(root.join("late.txt"), "not reviewed\n").expect("write late file");
        assert!(git(&root, &["add", "late.txt"]).status.success());
        let changed = staged_diff(&root).await.expect("read changed diff");
        assert_ne!(reviewed, changed);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn collect_files_selective_skips_paths_outside_repo_root() {
        let root =
            std::env::temp_dir().join(format!("repo-reaper-git-ops-{}", uuid::Uuid::new_v4()));
        let outside =
            std::env::temp_dir().join(format!("repo-reaper-secret-{}.txt", uuid::Uuid::new_v4()));
        let nested = root.join("src");
        fs::create_dir_all(&nested).expect("create repo root");
        fs::write(nested.join("main.rs"), "fn main() {}\n").expect("write repo file");
        fs::write(&outside, "do not read me\n").expect("write outside file");

        let output = collect_files_selective_sync(
            &root,
            &[
                "src/main.rs".to_string(),
                format!(
                    "../{}",
                    outside.file_name().unwrap_or_default().to_string_lossy()
                ),
            ],
            10_000,
        );

        assert!(output.contains("src/main.rs"));
        assert!(!output.contains("do not read me"));

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&outside);
    }

    #[test]
    fn collect_mentioned_files_finds_pipeline_configs_by_name_or_stem() {
        let root =
            std::env::temp_dir().join(format!("repo-reaper-git-ops-{}", uuid::Uuid::new_v4()));
        let pipelines = root.join("configs").join("pipelines");
        fs::create_dir_all(&pipelines).expect("create pipeline dir");
        fs::write(
            pipelines.join("measurement_track_fish_in_3d_from_rect_disp.pipe"),
            "process tracker\n",
        )
        .expect("write pipeline");
        fs::write(
            pipelines.join("common_stereo_fish_tracker.pipe"),
            "process common\n",
        )
        .expect("write common pipeline");

        let files = super::collect_mentioned_files_sync(
            &root,
            "measurement_track_fish_in_3d_from_rect_disp failed; common_stereo_fish_tracker is included",
            8,
        );

        assert!(files
            .iter()
            .any(|path| path.ends_with("measurement_track_fish_in_3d_from_rect_disp.pipe")));
        assert!(files
            .iter()
            .any(|path| path.ends_with("common_stereo_fish_tracker.pipe")));

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn run_tests_requires_separate_host_execution_opt_in() {
        let _guard = ENV_LOCK.lock().await;
        let previous_enabled = env::var("REAPER_ENABLE_UNTRUSTED_TESTS").ok();
        let previous_sandbox = env::var("REAPER_TEST_SANDBOX").ok();
        let previous_allow_host = env::var("REAPER_ALLOW_HOST_TESTS").ok();
        let root =
            std::env::temp_dir().join(format!("repo-reaper-git-ops-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).expect("create repo root");

        env::set_var("REAPER_ENABLE_UNTRUSTED_TESTS", "true");
        env::set_var("REAPER_TEST_SANDBOX", "host");
        env::remove_var("REAPER_ALLOW_HOST_TESTS");

        let result = run_tests(&root, false).await;

        assert!(!result.passed());
        assert_eq!(result.status, TestExecutionStatus::Disabled);
        assert_eq!(result.runner, "host-disabled");
        assert!(result.output.contains("REAPER_ALLOW_HOST_TESTS=true"));

        env::set_var("REAPER_ALLOW_HOST_TESTS", "true");
        let no_runner = run_tests(&root, false).await;
        assert_eq!(no_runner.status, TestExecutionStatus::Skipped);
        assert!(no_runner.requires_draft());
        assert_eq!(no_runner.runner, "none");

        let _ = fs::remove_dir_all(&root);
        restore_env_var("REAPER_ENABLE_UNTRUSTED_TESTS", previous_enabled);
        restore_env_var("REAPER_TEST_SANDBOX", previous_sandbox);
        restore_env_var("REAPER_ALLOW_HOST_TESTS", previous_allow_host);
    }

    #[tokio::test]
    async fn trusted_repository_can_enter_the_sandbox_without_global_opt_in() {
        let _guard = ENV_LOCK.lock().await;
        let previous_enabled = env::var("REAPER_ENABLE_UNTRUSTED_TESTS").ok();
        let previous_sandbox = env::var("REAPER_TEST_SANDBOX").ok();
        let root =
            std::env::temp_dir().join(format!("repo-reaper-git-ops-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).expect("create repo root");

        env::remove_var("REAPER_ENABLE_UNTRUSTED_TESTS");
        env::remove_var("REAPER_TEST_SANDBOX");

        let result = run_tests(&root, true).await;
        assert_eq!(result.status, TestExecutionStatus::Skipped);
        assert_eq!(result.runner, "none");

        let _ = fs::remove_dir_all(&root);
        restore_env_var("REAPER_ENABLE_UNTRUSTED_TESTS", previous_enabled);
        restore_env_var("REAPER_TEST_SANDBOX", previous_sandbox);
    }
}
