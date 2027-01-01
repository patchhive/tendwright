use anyhow::{anyhow, Result};
use patchhive_github_pr::GitHubPrClient;
use patchhive_product_core::github_api::github_api_base;
use patchhive_product_core::github_auth::{
    github_write_token, verify_github_token_value, REPO_REAPER_GITHUB_TOKEN_RW,
};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, USER_AGENT};
use reqwest::{Client, StatusCode};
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

/// Like [`gh_get`], where "not found" is an answer.
async fn gh_find(http: &Client, path: &str, token: Option<&str>) -> Result<Option<Value>> {
    let resp = http
        .get(format!("{}{path}", github_api_base()))
        .headers(gh_headers(token)?)
        .send()
        .await?;
    match resp.status() {
        StatusCode::NOT_FOUND => Ok(None),
        status if status.is_success() => Ok(Some(resp.json().await?)),
        status => Err(anyhow!("GitHub GET {path} -> {status}")),
    }
}

/// Whether GitHub names RepoReaper's account as an administrator of the repository.
pub async fn administers(http: &Client, repo: &str) -> Result<bool> {
    let token = repo_reaper_github_token()
        .ok_or_else(|| anyhow!("there is no GitHub token that can write"))?;
    let repository = gh_get(http, &format!("/repos/{repo}"), &[], Some(&token)).await?;
    Ok(repository["permissions"]["admin"] == true)
}

/// The last check before GitHub. A run can take long enough for an owner to opt out during it.
async fn refuse_unwanted_write(http: &Client, path: &str) -> Result<()> {
    let mut parts = path.trim_start_matches("/repos/").split('/');
    let (Some(owner), Some(name)) = (parts.next(), parts.next()) else {
        return Err(anyhow!("GitHub write path {path} names no repository"));
    };
    match crate::db::github_write_refusal(http, &format!("{owner}/{name}")).await {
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
    refuse_unwanted_write(http, path).await?;
    patchhive_product_core::emergency_stop::check()?;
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

/// RepoReaper changes only its own comments with this. That stays possible during an emergency
/// stop, so that none of them goes on saying that it is at work.
pub async fn gh_patch(
    http: &Client,
    path: &str,
    body: &Value,
    token: Option<&str>,
) -> Result<Value> {
    refuse_unwanted_write(http, path).await?;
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

/// Whether the bot already has an open pull request or a pushed branch for this work.
///
/// An error means that nobody knows. A patch that is paid for then may not be publishable.
pub async fn gh_check_duplicate(
    http: &Client,
    repo: &str,
    branch: &str,
    user: &str,
    token: Option<&str>,
) -> Result<bool> {
    let head = format!("{user}:{branch}");
    let open = gh_get(
        http,
        &format!("/repos/{repo}/pulls"),
        &[("state", "open"), ("head", &head)],
        token,
    )
    .await?;
    if open.as_array().is_some_and(|pulls| !pulls.is_empty()) {
        return Ok(true);
    }

    let name = repo.split('/').nth(1).unwrap_or(repo);
    let mut fork = format!("{user}/{name}");
    let Some(found) = gh_find(http, &format!("/repos/{fork}"), token).await? else {
        return Ok(false);
    };
    // The bot can have forked another repository with this name. This one's fork is then called
    // otherwise, and only GitHub knows how.
    if let Some(parent) = found["parent"]["full_name"].as_str() {
        if !parent.eq_ignore_ascii_case(repo) {
            fork = gh_fork(http, repo, token, Some(user)).await?["full_name"]
                .as_str()
                .ok_or_else(|| anyhow!("GitHub did not name the fork of {repo}"))?
                .to_string();
        }
    }
    let path = format!("/repos/{fork}/git/ref/heads/{branch}");
    Ok(gh_find(http, &path, token).await?.is_some())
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

/// The repository and number in a pull request's address, on the site or in the API.
fn pull_from_url(url: &str) -> Option<(String, i64)> {
    let (before, tail) = url
        .split_once("/pulls/")
        .or_else(|| url.split_once("/pull/"))?;
    let digits = tail.split(|ch: char| !ch.is_ascii_digit()).next()?;
    Some((repo_at_end(before)?, digits.parse().ok()?))
}

fn repo_at_end(path: &str) -> Option<String> {
    let mut parts = path.rsplit('/');
    let (name, owner) = (parts.next()?, parts.next()?);
    (!name.is_empty() && !owner.is_empty()).then(|| format!("{owner}/{name}"))
}

/// Whether a pull request that mentions the issue is in the issue's own repository.
///
/// A number means nothing in another one. `ours` holds more than one name after a rename.
fn is_ours(url: &str, ours: &[String]) -> bool {
    pull_from_url(url)
        .is_none_or(|(repo, _)| ours.iter().any(|name| name.eq_ignore_ascii_case(&repo)))
}

fn collect_linked_pr_candidates(event: &Value, ours: &[String], candidates: &mut BTreeSet<i64>) {
    for value in [
        &event["source"]["issue"]["pull_request"]["url"],
        &event["source"]["issue"]["html_url"],
        &event["subject"]["url"],
        &event["subject"]["html_url"],
        &event["pull_request"]["url"],
        &event["pull_request"]["html_url"],
    ] {
        if let Some(url) = value.as_str() {
            if let Some((_, number)) = pull_from_url(url).filter(|_| is_ours(url, ours)) {
                candidates.insert(number);
            }
        }
    }
}

fn open_linked_pr_from_timeline_event(event: &Value, ours: &[String]) -> Option<OpenLinkedPr> {
    [
        &event["source"]["issue"],
        &event["subject"],
        &event["pull_request"],
    ]
    .into_iter()
    .filter_map(open_linked_pr_from_issue)
    .find(|pr| is_ours(&pr.html_url, ours))
}

pub async fn gh_find_open_linked_pr(
    http: &Client,
    repo: &str,
    number: i64,
    issue_url: &str,
    token: Option<&str>,
) -> Result<Option<OpenLinkedPr>> {
    // After a rename GitHub answers to the old name, and writes the new one.
    let mut ours = vec![repo.to_string()];
    ours.extend(
        issue_url
            .split_once("/issues/")
            .and_then(|(before, _)| repo_at_end(before)),
    );
    let timeline = gh_get(
        http,
        &format!("/repos/{repo}/issues/{number}/timeline"),
        &[("per_page", "100")],
        token,
    )
    .await?;

    let mut candidates = BTreeSet::new();
    for event in timeline.as_array().into_iter().flatten() {
        if let Some(pr) = open_linked_pr_from_timeline_event(event, &ours) {
            return Ok(Some(pr));
        }
        collect_linked_pr_candidates(event, &ours, &mut candidates);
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

/// Starts every managed comment. Older versions put a run and an attempt after the number.
const MARKER_START: &str = "<!-- patchhive:repo-reaper:";

const REPO_REAPER_OLD_COMMENT_FOOTER: &str = "Generated autonomously by **RepoReaper by [PatchHive](https://github.com/patchhive)**. This managed comment is updated instead of posting a new status comment on each retry.";
const REPO_REAPER_TIMELINE_COMMENT_FOOTER: &str = "Generated autonomously by **RepoReaper by [PatchHive](https://github.com/patchhive)**. This managed comment records RepoReaper status updates for this issue instead of posting a new comment on each retry.";
const REPO_REAPER_COMMENT_FOOTER: &str = "Generated autonomously by **RepoReaper by [PatchHive](https://github.com/patchhive)**. This managed comment is updated as the attempt moves from progress to outcome.";

/// Whether this is the status comment that `bot` keeps on an issue. Anyone can copy the marker.
pub fn is_managed_comment(comment: &Value, bot: &str) -> bool {
    let author = comment["user"]["login"].as_str().unwrap_or("");
    let body = comment["body"].as_str().unwrap_or("");
    author.eq_ignore_ascii_case(bot)
        && (body.contains(MARKER_START)
            || (body.contains("RepoReaper") && body.contains("hunting this bug")))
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

/// Every comment on the issue, oldest first.
pub async fn gh_issue_comments(
    http: &Client,
    repo: &str,
    number: i64,
    token: Option<&str>,
) -> Result<Vec<Value>> {
    let path = format!("/repos/{repo}/issues/{number}/comments");
    let mut comments = Vec::new();
    for page in 1.. {
        let query = [("per_page", "100"), ("page", &page.to_string())];
        let answer = gh_get(http, &path, &query, token).await?;
        let found = answer
            .as_array()
            .ok_or_else(|| anyhow!("GitHub GET {path} did not return a list"))?;
        comments.extend_from_slice(found);
        if found.len() < 100 {
            break;
        }
    }
    Ok(comments)
}

/// Update the bot's comment on this issue, or write it if there is none.
///
/// If GitHub can't say whether there is one, nothing is written.
pub async fn gh_upsert_repo_reaper_issue_comment(
    http: &Client,
    repo: &str,
    number: i64,
    body: &str,
    token: &str,
) -> Result<Value> {
    let bot = verify_github_token_value(http, token).await?.login;
    let marker = format!("{MARKER_START}{repo}#{number} -->");
    let body = serde_json::json!({ "body": repo_reaper_managed_comment_body(&marker, body) });
    let comments = gh_issue_comments(http, repo, number, Some(token)).await?;
    // The newest, because older versions could leave several.
    let existing = comments
        .iter()
        .rfind(|comment| is_managed_comment(comment, &bot));
    let Some(existing) = existing else {
        let path = format!("/repos/{repo}/issues/{number}/comments");
        return gh_post(http, &path, &body, Some(token)).await;
    };
    let id = existing["id"]
        .as_i64()
        .ok_or_else(|| anyhow!("Existing RepoReaper issue comment was missing an id"))?;
    let path = format!("/repos/{repo}/issues/comments/{id}");
    gh_patch(http, &path, &body, Some(token)).await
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
        collect_linked_pr_candidates, gh_headers, open_linked_pr_from_timeline_event,
        validated_token,
    };
    use serde_json::json;
    use std::collections::BTreeSet;

    /// GitHub writes a repository's name the way its owner does.
    fn ours() -> Vec<String> {
        vec!["Acme/Project".into()]
    }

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

        let pr = open_linked_pr_from_timeline_event(&event, &ours())
            .expect("open PR should be detected");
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

        assert!(open_linked_pr_from_timeline_event(&event, &ours()).is_none());
        collect_linked_pr_candidates(&event, &ours(), &mut candidates);
        assert!(candidates.contains(&42));
    }

    #[test]
    fn a_pull_request_in_another_repository_is_no_answer() {
        for state in ["open", "closed"] {
            let event = json!({ "source": { "issue": {
                "number": 42, "title": "mentions it", "state": state,
                "html_url": "https://github.com/acme/other/pull/42",
                "pull_request": { "url": "https://api.github.com/repos/acme/other/pulls/42" },
            } } });
            let mut candidates = BTreeSet::new();
            collect_linked_pr_candidates(&event, &ours(), &mut candidates);
            assert!(candidates.is_empty(), "{state}");
            assert!(
                open_linked_pr_from_timeline_event(&event, &ours()).is_none(),
                "{state}"
            );
        }
    }
}
