use anyhow::{anyhow, Result};
use patchhive_github_pr::GitHubPrClient;
use patchhive_product_core::github_api::github_api_base;
use patchhive_product_core::github_auth::{github_write_token, REPO_REAPER_GITHUB_TOKEN_RW};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, USER_AGENT};
use reqwest::Client;
use serde_json::Value;
use std::collections::BTreeSet;
use std::time::Duration;
use tokio::time::sleep;

pub fn repo_reaper_github_token() -> Option<String> {
    github_write_token(REPO_REAPER_GITHUB_TOKEN_RW)
}

fn bot_token() -> String {
    repo_reaper_github_token().unwrap_or_default()
}

fn pr_client(http: &Client, token: Option<&str>) -> GitHubPrClient {
    GitHubPrClient::new(
        http.clone(),
        token
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(repo_reaper_github_token),
        "repo-reaper/0.1",
    )
}

pub(crate) fn validated_token(token: Option<&str>) -> Result<Option<String>> {
    let supplied = token.is_some();
    let raw = token.map(str::to_string).unwrap_or_else(bot_token);
    let token = raw.trim();
    if token.is_empty() {
        if supplied || !raw.is_empty() {
            return Err(anyhow!("GitHub token cannot be empty or whitespace"));
        }
        return Ok(None);
    }
    if token.chars().any(char::is_control) {
        return Err(anyhow!("GitHub token contains invalid control characters"));
    }
    Ok(Some(token.to_string()))
}

fn gh_headers(token: Option<&str>) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    if let Some(token) = validated_token(token)? {
        let value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|error| {
            anyhow!("GitHub token is not valid for an Authorization header: {error}")
        })?;
        headers.insert(AUTHORIZATION, value);
    }
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/vnd.github+json"),
    );
    headers.insert(
        "X-GitHub-Api-Version",
        HeaderValue::from_static("2022-11-28"),
    );
    headers.insert(USER_AGENT, HeaderValue::from_static("repo-reaper/0.1"));
    Ok(headers)
}

pub async fn gh_get(
    http: &Client,
    path: &str,
    params: &[(&str, &str)],
    token: Option<&str>,
) -> Result<Value> {
    let resp = http
        .get(format!("{}{path}", github_api_base()))
        .headers(gh_headers(token)?)
        .query(params)
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        return Err(anyhow!("GitHub GET {path} -> {status}"));
    }
    Ok(resp.json().await?)
}

/// The last check before GitHub. A run can take long enough for an owner to opt out during it.
fn refuse_unwanted_write(path: &str) -> Result<()> {
    let mut parts = path.trim_start_matches("/repos/").split('/');
    let (Some(owner), Some(name)) = (parts.next(), parts.next()) else {
        return Err(anyhow!("GitHub write path {path} names no repository"));
    };
    match crate::db::github_write_refusal(&format!("{owner}/{name}")) {
        Some(reason) => Err(anyhow!(reason)),
        None => Ok(()),
    }
}

pub async fn gh_post(
    http: &Client,
    path: &str,
    body: &Value,
    token: Option<&str>,
) -> Result<Value> {
    refuse_unwanted_write(path)?;
    let resp = http
        .post(format!("{}{path}", github_api_base()))
        .headers(gh_headers(token)?)
        .json(body)
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let accepted_permissions = resp
            .headers()
            .get("x-accepted-github-permissions")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let oauth_scopes = resp
            .headers()
            .get("x-oauth-scopes")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let text = resp.text().await.unwrap_or_default();
        let mut detail = format!("GitHub POST {path} -> {status}: {text}");
        if let Some(permissions) = accepted_permissions {
            detail.push_str(&format!("; accepted-permissions={permissions}"));
        }
        if let Some(scopes) = oauth_scopes {
            detail.push_str(&format!("; token-scopes={scopes}"));
        }
        return Err(anyhow!(detail));
    }
    Ok(resp.json().await?)
}

pub async fn gh_patch(
    http: &Client,
    path: &str,
    body: &Value,
    token: Option<&str>,
) -> Result<Value> {
    refuse_unwanted_write(path)?;
    let resp = http
        .patch(format!("{}{path}", github_api_base()))
        .headers(gh_headers(token)?)
        .json(body)
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let accepted_permissions = resp
            .headers()
            .get("x-accepted-github-permissions")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let oauth_scopes = resp
            .headers()
            .get("x-oauth-scopes")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let text = resp.text().await.unwrap_or_default();
        let mut detail = format!("GitHub PATCH {path} -> {status}: {text}");
        if let Some(permissions) = accepted_permissions {
            detail.push_str(&format!("; accepted-permissions={permissions}"));
        }
        if let Some(scopes) = oauth_scopes {
            detail.push_str(&format!("; token-scopes={scopes}"));
        }
        return Err(anyhow!(detail));
    }
    Ok(resp.json().await?)
}

pub async fn gh_delete(http: &Client, path: &str, token: Option<&str>) -> Result<()> {
    let resp = http
        .delete(format!("{}{path}", github_api_base()))
        .headers(gh_headers(token)?)
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!(
            "gh_delete {path}: HTTP {} — {}",
            status.as_u16(),
            body.chars().take(200).collect::<String>(),
        );
    }
    Ok(())
}

pub async fn gh_fork(
    http: &Client,
    repo: &str,
    token: Option<&str>,
    bot_user: Option<&str>,
) -> Result<Value> {
    let user = bot_user
        .map(|s| s.to_string())
        .unwrap_or_else(|| std::env::var("BOT_GITHUB_USER").unwrap_or_default());
    let tok = token.map(|s| s.to_string()).unwrap_or_else(bot_token);
    let repo_name = repo.split('/').nth(1).unwrap_or(repo);

    let expected = format!("{user}/{repo_name}");
    let fork_request = gh_post(
        http,
        &format!("/repos/{repo}/forks"),
        &serde_json::json!({}),
        token,
    )
    .await;
    let fork_request_full_name = match fork_request {
        Ok(fork) => fork["full_name"].as_str().map(str::to_string),
        Err(error) => {
            if let Ok(fork) = gh_get(http, &format!("/repos/{expected}"), &[], Some(&tok)).await {
                if fork["full_name"].is_string() {
                    return Ok(fork);
                }
            }
            return Err(anyhow!(
                "Fork request failed: {repo}; expected fork {expected}; {error}"
            ));
        }
    };

    // GitHub picks the fork's name; a second repository called `app` becomes `app-1`.
    let actual = fork_request_full_name.as_deref().unwrap_or(&expected);
    let mut delay = Duration::from_secs(1);
    for attempt in 0..5 {
        sleep(delay).await;
        if let Ok(fork) = gh_get(http, &format!("/repos/{actual}"), &[], Some(&tok)).await {
            if fork["full_name"].is_string() {
                return Ok(fork);
            }
        }
        delay = delay.saturating_mul(2); // 1s, 2s, 4s, 8s, 16s
        tracing::debug!(
            "gh_fork {repo}: attempt {}/5 not ready, retrying in {delay:?}",
            attempt + 1
        );
    }
    Err(anyhow!("Fork timed out: {repo}; {actual} was not visible"))
}

/// Bring the fork's copy of the default branch up to date, and return the branch's name.
///
/// GitHub keeps a fork as old as its last sync. Work based on that would patch code that
/// may no longer exist.
pub async fn gh_sync_fork(
    http: &Client,
    repo: &str,
    fork: &str,
    token: Option<&str>,
) -> Result<String> {
    let branch = gh_default_branch(http, repo, token)
        .await
        .ok_or_else(|| anyhow!("Could not read the default branch of {repo}"))?;
    gh_post(
        http,
        &format!("/repos/{fork}/merge-upstream"),
        &serde_json::json!({ "branch": branch }),
        token,
    )
    .await
    .map_err(|error| {
        anyhow!(
            "Could not bring {fork} up to date with {repo}. If GitHub mentions workflows, the token needs the workflow scope. {error}"
        )
    })?;
    let owner = repo.split('/').next().unwrap_or(repo);
    let comparison = gh_get(
        http,
        &format!("/repos/{fork}/compare/{owner}:{branch}...{branch}"),
        &[],
        token,
    )
    .await?;
    match comparison["ahead_by"].as_u64() {
        Some(0) => Ok(branch),
        Some(ahead) => Err(anyhow!(
            "{fork} has {ahead} commits on {branch} that {repo} does not have. They would end up in the pull request. Remove them, or delete the fork so that a new one is made."
        )),
        None => Err(anyhow!("GitHub did not compare {fork} with {repo}")),
    }
}

pub async fn gh_check_duplicate(
    http: &Client,
    repo: &str,
    branch: &str,
    bot_user: Option<&str>,
    token: Option<&str>,
) -> bool {
    let user = bot_user
        .map(|s| s.to_string())
        .unwrap_or_else(|| std::env::var("BOT_GITHUB_USER").unwrap_or_default());
    let repo_name = repo.split('/').nth(1).unwrap_or(repo);
    let head = format!("{user}:{branch}");

    let prs = gh_get(
        http,
        &format!("/repos/{repo}/pulls"),
        &[("state", "open"), ("head", &head)],
        token,
    )
    .await;
    if let Ok(v) = prs {
        if v.as_array().map(|a| !a.is_empty()).unwrap_or(false) {
            return true;
        }
    }

    let branches = gh_get(
        http,
        &format!("/repos/{user}/{repo_name}/branches"),
        &[],
        token,
    )
    .await;
    if let Ok(v) = branches {
        if v.as_array()
            .into_iter()
            .flatten()
            .any(|b| b["name"].as_str() == Some(branch))
        {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenLinkedPr {
    pub number: i64,
    pub title: String,
    pub html_url: String,
}

impl OpenLinkedPr {
    pub fn detail(&self) -> String {
        let mut detail = format!("Existing open linked PR #{}", self.number);
        if !self.title.trim().is_empty() {
            detail.push_str(&format!(": {}", self.title.trim()));
        }
        if !self.html_url.trim().is_empty() {
            detail.push_str(&format!(" ({})", self.html_url.trim()));
        }
        detail
    }
}

fn open_linked_pr_from_issue(issue: &Value) -> Option<OpenLinkedPr> {
    if !issue["pull_request"].is_object() || issue["state"].as_str() != Some("open") {
        return None;
    }

    Some(OpenLinkedPr {
        number: issue["number"].as_i64()?,
        title: issue["title"].as_str().unwrap_or("").to_string(),
        html_url: issue["html_url"].as_str().unwrap_or("").to_string(),
    })
}

fn pr_number_from_url(url: &str) -> Option<i64> {
    let (_, tail) = url.split_once("/pulls/")?;
    tail.split(|ch: char| !ch.is_ascii_digit())
        .next()
        .and_then(|value| value.parse::<i64>().ok())
}

fn collect_linked_pr_candidates(event: &Value, candidates: &mut BTreeSet<i64>) {
    for value in [
        &event["source"]["issue"]["pull_request"]["url"],
        &event["source"]["issue"]["html_url"],
        &event["subject"]["url"],
        &event["subject"]["html_url"],
        &event["pull_request"]["url"],
        &event["pull_request"]["html_url"],
    ] {
        if let Some(url) = value.as_str() {
            if let Some(number) = pr_number_from_url(url) {
                candidates.insert(number);
            }
        }
    }
}

fn open_linked_pr_from_timeline_event(event: &Value) -> Option<OpenLinkedPr> {
    open_linked_pr_from_issue(&event["source"]["issue"])
        .or_else(|| open_linked_pr_from_issue(&event["subject"]))
        .or_else(|| open_linked_pr_from_issue(&event["pull_request"]))
}

pub async fn gh_find_open_linked_pr(
    http: &Client,
    repo: &str,
    number: i64,
    token: Option<&str>,
) -> Result<Option<OpenLinkedPr>> {
    let timeline = gh_get(
        http,
        &format!("/repos/{repo}/issues/{number}/timeline"),
        &[("per_page", "100")],
        token,
    )
    .await?;

    let mut candidates = BTreeSet::new();
    for event in timeline.as_array().into_iter().flatten() {
        if let Some(pr) = open_linked_pr_from_timeline_event(event) {
            return Ok(Some(pr));
        }
        collect_linked_pr_candidates(event, &mut candidates);
    }

    let client = pr_client(http, token);
    for pr_number in candidates {
        let pr = client.fetch_pull_request(repo, pr_number).await?;
        if pr.state == "open" {
            return Ok(Some(OpenLinkedPr {
                number: pr.number,
                title: pr.title,
                html_url: pr.html_url,
            }));
        }
    }

    Ok(None)
}

pub async fn gh_comment_issue(
    http: &Client,
    repo: &str,
    number: i64,
    body: &str,
    token: Option<&str>,
) {
    let _ = gh_post(
        http,
        &format!("/repos/{repo}/issues/{number}/comments"),
        &serde_json::json!({"body": body}),
        token,
    )
    .await;
}

fn markdown_code_field(body: &str, label: &str) -> Option<String> {
    let needle = format!("**{label}:** `");
    let value_start = body.find(&needle)? + needle.len();
    let rest = &body[value_start..];
    let value_end = rest.find('`')?;
    Some(rest[..value_end].trim().to_string())
}

fn repo_reaper_issue_marker(repo: &str, number: i64, run: &str, attempt: &str) -> String {
    format!("<!-- patchhive:repo-reaper:{repo}#{number}:{run}:{attempt} -->")
}

fn legacy_repo_reaper_issue_marker(
    repo: &str,
    number: i64,
    stage: &str,
    run: &str,
    attempt: &str,
) -> String {
    format!("<!-- patchhive:repo-reaper:{repo}#{number}:{stage}:{run}:{attempt} -->")
}

const REPO_REAPER_OLD_COMMENT_FOOTER: &str = "Generated autonomously by **RepoReaper by [PatchHive](https://github.com/patchhive)**. This managed comment is updated instead of posting a new status comment on each retry.";
const REPO_REAPER_TIMELINE_COMMENT_FOOTER: &str = "Generated autonomously by **RepoReaper by [PatchHive](https://github.com/patchhive)**. This managed comment records RepoReaper status updates for this issue instead of posting a new comment on each retry.";
const REPO_REAPER_COMMENT_FOOTER: &str = "Generated autonomously by **RepoReaper by [PatchHive](https://github.com/patchhive)**. This managed comment is updated as the attempt moves from progress to outcome.";

fn is_repo_reaper_managed_comment(comment: &Value, markers: &[&str]) -> bool {
    let body = comment["body"].as_str().unwrap_or("");
    if markers.iter().any(|marker| body.contains(marker)) {
        return true;
    }
    let author = comment["user"]["login"].as_str().unwrap_or("");
    author == "patchhive" && body.contains("RepoReaper") && body.contains("hunting this bug")
}

fn clean_repo_reaper_comment_body(body: &str, marker: &str) -> String {
    body.replace(marker, "")
        .replace(REPO_REAPER_OLD_COMMENT_FOOTER, "")
        .replace(REPO_REAPER_TIMELINE_COMMENT_FOOTER, "")
        .replace(REPO_REAPER_COMMENT_FOOTER, "")
        .trim()
        .to_string()
}

fn repo_reaper_managed_comment_body(marker: &str, body: &str) -> String {
    format!(
        "{marker}\n{}\n\n{REPO_REAPER_COMMENT_FOOTER}",
        clean_repo_reaper_comment_body(body, marker)
    )
}

pub async fn gh_upsert_repo_reaper_issue_comment(
    http: &Client,
    repo: &str,
    number: i64,
    body: &str,
    token: Option<&str>,
) -> Result<Value> {
    let run = markdown_code_field(body, "Run").unwrap_or_else(|| "unknown-run".to_string());
    let attempt =
        markdown_code_field(body, "Attempt").unwrap_or_else(|| "unknown-attempt".to_string());
    let marker = repo_reaper_issue_marker(repo, number, &run, &attempt);
    let legacy_attempt_marker =
        legacy_repo_reaper_issue_marker(repo, number, "attempt", &run, &attempt);
    let legacy_outcome_marker =
        legacy_repo_reaper_issue_marker(repo, number, "outcome", &run, &attempt);
    let managed_body = repo_reaper_managed_comment_body(&marker, body);
    let comments = gh_get(
        http,
        &format!("/repos/{repo}/issues/{number}/comments"),
        &[("per_page", "100")],
        token,
    )
    .await?;

    if let Some(existing) = comments.as_array().into_iter().flatten().find(|comment| {
        is_repo_reaper_managed_comment(
            comment,
            &[&marker, &legacy_attempt_marker, &legacy_outcome_marker],
        )
    }) {
        let id = existing["id"]
            .as_i64()
            .ok_or_else(|| anyhow!("Existing RepoReaper issue comment was missing an id"))?;
        return gh_patch(
            http,
            &format!("/repos/{repo}/issues/comments/{id}"),
            &serde_json::json!({ "body": managed_body }),
            token,
        )
        .await;
    }

    gh_post(
        http,
        &format!("/repos/{repo}/issues/{number}/comments"),
        &serde_json::json!({ "body": managed_body }),
        token,
    )
    .await
}

pub async fn gh_get_issue_context(
    http: &Client,
    repo: &str,
    number: i64,
    token: Option<&str>,
) -> String {
    let Ok(comments) = gh_get(
        http,
        &format!("/repos/{repo}/issues/{number}/comments"),
        &[("per_page", "20")],
        token,
    )
    .await
    else {
        return String::new();
    };
    comments
        .as_array()
        .into_iter()
        .flatten()
        .take(10)
        .map(|c| {
            format!(
                "**@{}**: {}",
                c["user"]["login"].as_str().unwrap_or("?"),
                c["body"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(600)
                    .collect::<String>()
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub async fn gh_check_rate_limit(http: &Client, token: Option<&str>) -> Value {
    let Ok(data) = gh_get(http, "/rate_limit", &[], token).await else {
        return serde_json::json!({"remaining":-1,"limit":5000,"reset_in":0});
    };
    let core = &data["resources"]["core"];
    let remaining = core["remaining"].as_i64().unwrap_or(0);
    let limit = core["limit"].as_i64().unwrap_or(5000);
    let reset = core["reset"].as_i64().unwrap_or(0);
    let reset_in = (reset - chrono::Utc::now().timestamp()).max(0);
    serde_json::json!({
        "remaining": remaining, "limit": limit,
        "reset_at": reset, "reset_in": reset_in,
        "pct_used": (100.0 * (1.0 - remaining as f64 / limit.max(1) as f64)) as i64,
    })
}

pub async fn gh_poll_pr(http: &Client, repo: &str, pr_number: i64, token: Option<&str>) -> Value {
    let Ok(pr) = pr_client(http, token)
        .fetch_pull_request(repo, pr_number)
        .await
    else {
        return serde_json::json!({"state":"unknown","merged":false});
    };
    let reviews = gh_get(
        http,
        &format!("/repos/{repo}/pulls/{pr_number}/reviews"),
        &[],
        token,
    )
    .await
    .unwrap_or_default();
    let review_state = reviews
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find(|r| {
            matches!(
                r["state"].as_str(),
                Some("APPROVED") | Some("CHANGES_REQUESTED") | Some("COMMENTED")
            )
        })
        .and_then(|r| r["state"].as_str())
        .unwrap_or("")
        .to_string();
    serde_json::json!({
        "state": pr.state, "merged": pr.merged, "draft": pr.draft,
        "review_state": review_state, "title": pr.title, "url": pr.html_url,
    })
}

pub async fn gh_delete_branch(
    http: &Client,
    repo: &str,
    branch: &str,
    bot_user: Option<&str>,
    token: Option<&str>,
) {
    let user = bot_user
        .map(|s| s.to_string())
        .unwrap_or_else(|| std::env::var("BOT_GITHUB_USER").unwrap_or_default());
    let repo_name = repo.split('/').nth(1).unwrap_or(repo);
    let _ = gh_delete(
        http,
        &format!("/repos/{user}/{repo_name}/git/refs/heads/{branch}"),
        token,
    )
    .await;
}

pub async fn gh_default_branch(http: &Client, repo: &str, token: Option<&str>) -> Option<String> {
    gh_get(http, &format!("/repos/{repo}"), &[], token)
        .await
        .ok()?
        .get("default_branch")?
        .as_str()
        .map(|s| s.to_string())
}

pub async fn gh_pr_base_branch(
    http: &Client,
    repo: &str,
    pr_number: i64,
    token: Option<&str>,
) -> Option<String> {
    let pr = pr_client(http, token)
        .fetch_pull_request(repo, pr_number)
        .await
        .ok()?;
    if pr.base_ref.trim().is_empty() {
        None
    } else {
        Some(pr.base_ref)
    }
}

pub async fn search_repos(http: &Client, query: &str, max_repos: usize) -> Result<Vec<Value>> {
    if max_repos == 0 {
        return Ok(Vec::new());
    }
    // GitHub Search API caps per_page at 100. Paginate when max_repos exceeds the cap.
    let mut all_items = Vec::new();
    let per_page = max_repos.min(100);
    let pages_needed = max_repos.div_ceil(per_page);

    for page in 1..=pages_needed {
        let data = gh_get(
            http,
            "/search/repositories",
            &[
                ("q", query),
                ("sort", "updated"),
                ("per_page", &per_page.to_string()),
                ("page", &page.to_string()),
            ],
            None,
        )
        .await?;
        if let Some(items) = data["items"].as_array() {
            all_items.extend(items.clone());
        }
        // Stop early if GitHub returned fewer items than requested (last page).
        if data["items"].as_array().is_none_or(|a| a.len() < per_page) {
            break;
        }
    }
    all_items.truncate(max_repos);
    Ok(all_items)
}

#[cfg(test)]
mod tests {
    use super::{
        collect_linked_pr_candidates, gh_headers, is_repo_reaper_managed_comment,
        legacy_repo_reaper_issue_marker, open_linked_pr_from_timeline_event,
        repo_reaper_issue_marker, validated_token,
    };
    use serde_json::json;
    use std::collections::BTreeSet;

    #[test]
    fn github_token_is_trimmed_before_header_construction() {
        let headers = gh_headers(Some("  github-token  ")).expect("valid headers");
        assert_eq!(
            headers
                .get("authorization")
                .and_then(|value| value.to_str().ok()),
            Some("Bearer github-token")
        );
    }

    #[test]
    fn github_token_rejects_empty_and_control_characters() {
        assert!(validated_token(Some("  ")).is_err());
        assert!(validated_token(Some("token\nvalue")).is_err());
    }

    #[test]
    fn timeline_event_reports_open_source_pull_request() {
        let event = json!({
            "event": "cross-referenced",
            "source": {
                "issue": {
                    "number": 42,
                    "title": "fix existing bug",
                    "state": "open",
                    "html_url": "https://github.com/acme/project/pull/42",
                    "pull_request": {
                        "url": "https://api.github.com/repos/acme/project/pulls/42"
                    }
                }
            }
        });

        let pr = open_linked_pr_from_timeline_event(&event).expect("open PR should be detected");
        assert_eq!(pr.number, 42);
        assert_eq!(pr.title, "fix existing bug");
        assert_eq!(pr.html_url, "https://github.com/acme/project/pull/42");
    }

    #[test]
    fn timeline_event_ignores_closed_source_pull_request_but_collects_candidate() {
        let event = json!({
            "event": "cross-referenced",
            "source": {
                "issue": {
                    "number": 42,
                    "title": "old fix",
                    "state": "closed",
                    "html_url": "https://github.com/acme/project/pull/42",
                    "pull_request": {
                        "url": "https://api.github.com/repos/acme/project/pulls/42"
                    }
                }
            }
        });
        let mut candidates = BTreeSet::new();

        assert!(open_linked_pr_from_timeline_event(&event).is_none());
        collect_linked_pr_candidates(&event, &mut candidates);
        assert!(candidates.contains(&42));
    }

    #[test]
    fn issue_comment_marker_is_stable_across_attempt_lifecycle() {
        let marker = repo_reaper_issue_marker("acme/project", 10, "run-1", "attempt-1");

        assert_eq!(
            marker,
            "<!-- patchhive:repo-reaper:acme/project#10:run-1:attempt-1 -->"
        );
    }

    #[test]
    fn lifecycle_upsert_recognizes_legacy_attempt_marker() {
        let legacy =
            legacy_repo_reaper_issue_marker("acme/project", 10, "attempt", "run-1", "attempt-1");
        let comment = json!({
            "body": format!("{legacy}\nRepoReaper is working on this issue."),
            "user": {"login": "patchhive"}
        });

        assert!(is_repo_reaper_managed_comment(&comment, &[&legacy]));
    }
}
