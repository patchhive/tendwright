use anyhow::{anyhow, Context, Result};
use patchhive_product_core::{emergency_stop, github_api::github_api_base};
use reqwest::{
    header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, USER_AGENT},
    Client,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fmt,
    sync::{Arc, Mutex, PoisonError, Weak},
};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

use crate::models::{
    GitHubCheckRunRequest, GitHubCheckRunResult, GitHubCheckRunSummary, GitHubCommitHealth,
    GitHubCommitStatusRequest, GitHubCommitStatusResult, GitHubManagedCommentResult,
    GitHubMergeRequirements, GitHubPullRequestDetail, GitHubPullReview, GitHubPullReviewThread,
    GitHubPullReviewThreadComment, GitHubStatusContext,
};

#[derive(Clone)]
pub struct GitHubPrClient {
    client: Client,
    token: Option<String>,
    user_agent: String,
}

impl fmt::Debug for GitHubPrClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitHubPrClient")
            .field("token_configured", &self.token.is_some())
            .field("user_agent", &self.user_agent)
            .finish()
    }
}

impl GitHubPrClient {
    pub fn new(client: Client, token: Option<String>, user_agent: impl Into<String>) -> Self {
        Self {
            client,
            token: token
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
            user_agent: user_agent.into(),
        }
    }

    pub fn token_configured(&self) -> bool {
        self.token.is_some()
    }

    fn token_required(&self) -> Result<&str> {
        self.token
            .as_deref()
            .ok_or_else(|| anyhow!("GitHub token is required for this operation"))
    }

    fn headers(&self, accept: &str, require_token: bool) -> Result<HeaderMap> {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_str(&self.user_agent)?);
        headers.insert(
            "X-GitHub-Api-Version",
            HeaderValue::from_static("2022-11-28"),
        );
        headers.insert(ACCEPT, HeaderValue::from_str(accept)?);

        if require_token {
            headers.insert(
                AUTHORIZATION,
                HeaderValue::from_str(&format!("Bearer {}", self.token_required()?))?,
            );
        } else if let Some(token) = self.token.as_deref() {
            headers.insert(
                AUTHORIZATION,
                HeaderValue::from_str(&format!("Bearer {token}"))?,
            );
        }

        Ok(headers)
    }

    async fn get_json(&self, path: &str) -> Result<Value> {
        self.get_json_with_query(path, &[]).await
    }

    async fn get_json_with_query(&self, path: &str, query: &[(&str, String)]) -> Result<Value> {
        let response = self
            .client
            .get(format!("{}{path}", github_api_base()))
            .headers(self.headers("application/vnd.github+json", false)?)
            .query(query)
            .send()
            .await
            .with_context(|| format!("GitHub request failed for {path}"))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("GitHub GET {path} -> {status}: {body}"));
        }

        response
            .json::<Value>()
            .await
            .with_context(|| format!("Failed to decode GitHub JSON for {path}"))
    }

    async fn get_paginated_array(
        &self,
        path: &str,
        query: &[(&str, String)],
        array_key: Option<&str>,
    ) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        let mut page = 1u32;

        loop {
            let mut page_query = query.to_vec();
            page_query.push(("per_page", "100".to_string()));
            page_query.push(("page", page.to_string()));

            let value = self.get_json_with_query(path, &page_query).await?;
            let page_items = match array_key {
                Some(key) => value[key]
                    .as_array()
                    .cloned()
                    .ok_or_else(|| anyhow!("GitHub response field `{key}` was not an array"))?,
                None => value
                    .as_array()
                    .cloned()
                    .ok_or_else(|| anyhow!("GitHub response was not an array"))?,
            };

            let page_len = page_items.len();
            items.extend(page_items);

            if page_len < 100 {
                break;
            }
            page += 1;
        }

        Ok(items)
    }

    async fn get_text(&self, path: &str, accept: &str) -> Result<String> {
        let response = self
            .client
            .get(format!("{}{path}", github_api_base()))
            .headers(self.headers(accept, false)?)
            .send()
            .await
            .with_context(|| format!("GitHub request failed for {path}"))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow!("GitHub GET {path} -> {status}: {body}"));
        }

        response
            .text()
            .await
            .with_context(|| format!("Failed to decode GitHub text for {path}"))
    }

    async fn post_json(&self, path: &str, body: &Value) -> Result<Value> {
        let response = self
            .client
            .post(format!("{}{path}", github_api_base()))
            .headers(self.headers("application/vnd.github+json", true)?)
            .json(body)
            .send()
            .await
            .with_context(|| format!("GitHub POST failed for {path}"))?;

        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            return Err(anyhow!("GitHub POST {path} -> {status}: {text}"));
        }

        if response.status() == reqwest::StatusCode::NO_CONTENT {
            Ok(json!({}))
        } else {
            response
                .json::<Value>()
                .await
                .with_context(|| format!("Failed to decode GitHub JSON for {path}"))
        }
    }

    async fn post_json_with_headers(
        &self,
        path: &str,
        body: &Value,
        accept: &str,
    ) -> Result<Value> {
        let response = self
            .client
            .post(format!("{}{path}", github_api_base()))
            .headers(self.headers(accept, true)?)
            .json(body)
            .send()
            .await
            .with_context(|| format!("GitHub POST failed for {path}"))?;

        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            return Err(anyhow!("GitHub POST {path} -> {status}: {text}"));
        }

        response
            .json::<Value>()
            .await
            .with_context(|| format!("Failed to decode GitHub JSON for {path}"))
    }

    async fn patch_json(&self, path: &str, body: &Value) -> Result<Value> {
        emergency_stop::check()?;
        let response = self
            .client
            .patch(format!("{}{path}", github_api_base()))
            .headers(self.headers("application/vnd.github+json", true)?)
            .json(body)
            .send()
            .await
            .with_context(|| format!("GitHub PATCH failed for {path}"))?;

        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            return Err(anyhow!("GitHub PATCH {path} -> {status}: {text}"));
        }

        response
            .json::<Value>()
            .await
            .with_context(|| format!("Failed to decode GitHub JSON for {path}"))
    }

    pub async fn fetch_pull_request(
        &self,
        repo: &str,
        pr_number: i64,
    ) -> Result<GitHubPullRequestDetail> {
        validate_repo(repo)?;
        let value = self
            .get_json(&format!("/repos/{repo}/pulls/{pr_number}"))
            .await?;

        Ok(GitHubPullRequestDetail {
            repo: repo.to_string(),
            number: pr_number,
            state: value["state"].as_str().unwrap_or("").to_string(),
            merged: value["merged"].as_bool().unwrap_or(false),
            draft: value["draft"].as_bool().unwrap_or(false),
            mergeable: value["mergeable"].as_bool(),
            mergeable_state: value["mergeable_state"].as_str().unwrap_or("").to_string(),
            title: value["title"].as_str().unwrap_or("").to_string(),
            html_url: value["html_url"].as_str().unwrap_or("").to_string(),
            head_repo: value["head"]["repo"]["full_name"]
                .as_str()
                .unwrap_or(repo)
                .to_string(),
            head_sha: value["head"]["sha"].as_str().unwrap_or("").to_string(),
            head_ref: value["head"]["ref"].as_str().unwrap_or("").to_string(),
            base_ref: value["base"]["ref"].as_str().unwrap_or("").to_string(),
            additions: whole_number(&value["additions"]),
            deletions: whole_number(&value["deletions"]),
            changed_files: whole_number(&value["changed_files"]),
        })
    }

    pub async fn fetch_commit_health(&self, repo: &str, sha: &str) -> Result<GitHubCommitHealth> {
        validate_repo(repo)?;
        let sha = sha.trim();
        if sha.is_empty() {
            return Err(anyhow!("Commit SHA is required for commit health lookup"));
        }

        let statuses_value = self
            .get_json(&format!("/repos/{repo}/commits/{sha}/status?per_page=100"))
            .await?;
        let check_items = self
            .get_paginated_array(
                &format!("/repos/{repo}/commits/{sha}/check-runs"),
                &[],
                Some("check_runs"),
            )
            .await?;

        let mut status_items = statuses_value["statuses"]
            .as_array()
            .cloned()
            .ok_or_else(|| anyhow!("GitHub combined status response was not an array"))?;
        // A failing status on a later page counts as much as one on the first.
        if status_items.len() == 100 {
            status_items = self
                .get_paginated_array(
                    &format!("/repos/{repo}/commits/{sha}/status"),
                    &[],
                    Some("statuses"),
                )
                .await?;
        }

        let statuses = status_items
            .iter()
            .map(|item| GitHubStatusContext {
                context: item["context"].as_str().unwrap_or("").to_string(),
                state: item["state"].as_str().unwrap_or("").to_string(),
                description: item["description"].as_str().unwrap_or("").to_string(),
                target_url: item["target_url"].as_str().unwrap_or("").to_string(),
            })
            .collect::<Vec<_>>();
        let check_runs = check_items
            .iter()
            .map(|item| GitHubCheckRunSummary {
                name: item["name"].as_str().unwrap_or("").to_string(),
                status: item["status"].as_str().unwrap_or("").to_string(),
                conclusion: item["conclusion"].as_str().unwrap_or("").to_string(),
                html_url: item["html_url"].as_str().unwrap_or("").to_string(),
            })
            .collect::<Vec<_>>();

        let mut health = GitHubCommitHealth {
            combined_state: statuses_value["state"].as_str().unwrap_or("").to_string(),
            statuses,
            check_runs,
            ..GitHubCommitHealth::default()
        };

        health.count();
        Ok(health)
    }

    /// The checks and reviews that a branch requires before this pull request may go in.
    ///
    /// GitHub keeps them in two places, rulesets and the older branch protection, and shows
    /// both without admin access. How many approvals the older one wants is the exception, so
    /// `review_decision` has GitHub's own answer. An error means that some of it is unknown.
    pub async fn fetch_merge_requirements(
        &self,
        repo: &str,
        branch: &str,
        pr_number: i64,
    ) -> Result<GitHubMergeRequirements> {
        validate_repo(repo)?;
        let (owner, name) = split_repo(repo)?;
        let branch = branch
            .replace('%', "%25")
            .replace('#', "%23")
            .replace('?', "%3F");
        let rules = self
            .get_paginated_array(&format!("/repos/{repo}/rules/branches/{branch}"), &[], None)
            .await?;
        let protected = self
            .get_json(&format!("/repos/{repo}/branches/{branch}"))
            .await?;
        let reviews = self
            .post_json(
                "/graphql",
                &json!({
                    "query": "query PatchHiveReviewDecision($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { reviewDecision reviewRequests(first: 100) { nodes { asCodeOwner } } } } }",
                    "variables": { "owner": owner, "name": name, "number": pr_number },
                }),
            )
            .await?;
        graphql_result(&reviews)?;
        let reviews = &reviews["data"]["repository"]["pullRequest"];

        let mut required = GitHubMergeRequirements {
            review_decision: reviews["reviewDecision"].as_str().unwrap_or("").into(),
            ..GitHubMergeRequirements::default()
        };
        let contexts = protected["protection"]["required_status_checks"]["contexts"]
            .as_array()
            .ok_or_else(|| anyhow!("GitHub did not say which checks {branch} requires"))?;
        let mut checks: Vec<&Value> = contexts.iter().collect();
        for rule in &rules {
            let wanted = &rule["parameters"];
            match rule["type"].as_str() {
                Some("required_status_checks") => {
                    let listed = wanted["required_status_checks"].as_array();
                    checks.extend(listed.into_iter().flatten().map(|check| &check["context"]));
                }
                Some("pull_request") => {
                    let count = wanted["required_approving_review_count"].as_u64();
                    required.approvals = required.approvals.max(count.unwrap_or(0) as u32);
                    // GitHub's own answer leaves this out when no approvals are required.
                    let asked = reviews["reviewRequests"]["nodes"].as_array();
                    required.code_owner_review |= wanted["require_code_owner_review"] == true
                        && asked.is_some_and(|asked| {
                            asked.iter().any(|one| one["asCodeOwner"] == true)
                        });
                }
                _ => {}
            }
        }
        required.checks = checks
            .into_iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        Ok(required)
    }

    /// A file at a commit. `None` when it is not there.
    pub async fn fetch_file(&self, repo: &str, path: &str, commit: &str) -> Result<Option<String>> {
        validate_repo(repo)?;
        let mut url = reqwest::Url::parse(github_api_base())?;
        url.path_segments_mut()
            .map_err(|()| anyhow!("the GitHub address cannot have a path"))?
            .pop_if_empty()
            .push("repos")
            .extend(repo.split('/'))
            .push("contents")
            .extend(path.split('/'));
        url.query_pairs_mut().append_pair("ref", commit);
        let response = self
            .client
            .get(url)
            .headers(self.headers("application/vnd.github.raw+json", false)?)
            .send()
            .await
            .with_context(|| format!("GitHub request failed for {path}"))?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(anyhow!("GitHub GET {path} -> {}", response.status()));
        }
        Ok(Some(response.text().await?))
    }

    pub async fn fetch_pull_request_diff(&self, repo: &str, pr_number: i64) -> Result<String> {
        validate_repo(repo)?;
        self.get_text(
            &format!("/repos/{repo}/pulls/{pr_number}"),
            "application/vnd.github.v3.diff",
        )
        .await
    }

    pub async fn fetch_pull_request_reviews(
        &self,
        repo: &str,
        pr_number: i64,
    ) -> Result<Vec<GitHubPullReview>> {
        validate_repo(repo)?;
        let value = self
            .get_paginated_array(
                &format!("/repos/{repo}/pulls/{pr_number}/reviews"),
                &[],
                None,
            )
            .await?;

        Ok(value
            .iter()
            .map(|item| GitHubPullReview {
                id: item["id"].as_i64().unwrap_or(0),
                state: item["state"].as_str().unwrap_or("").to_string(),
                body: item["body"].as_str().unwrap_or("").to_string(),
                html_url: item["html_url"].as_str().unwrap_or("").to_string(),
                submitted_at: item["submitted_at"].as_str().unwrap_or("").to_string(),
                author_login: item["user"]["login"].as_str().unwrap_or("").to_string(),
            })
            .collect())
    }

    pub async fn fetch_pull_request_review_threads(
        &self,
        repo: &str,
        pr_number: i64,
    ) -> Result<Vec<GitHubPullReviewThread>> {
        validate_repo(repo)?;
        let (owner, name) = split_repo(repo)?;
        let query = r#"
query PatchHiveReviewThreads($owner: String!, $name: String!, $number: Int!, $cursor: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      reviewThreads(first: 100, after: $cursor) {
        pageInfo { hasNextPage endCursor }
        nodes {
          id
          path
          isResolved
          isOutdated
          comments(first: 100) {
            pageInfo { hasNextPage endCursor }
            nodes {
              id
              body
              url
              createdAt
              author {
                login
              }
            }
          }
        }
      }
    }
  }
}
"#;

        let mut result = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let value = self
                .post_json_with_headers(
                    "/graphql",
                    &json!({
                        "query": query,
                        "variables": {
                            "owner": owner,
                            "name": name,
                            "number": pr_number,
                            "cursor": cursor,
                        }
                    }),
                    "application/vnd.github+json",
                )
                .await?;
            graphql_result(&value)?;
            let connection = &value["data"]["repository"]["pullRequest"]["reviewThreads"];
            let threads = connection["nodes"]
                .as_array()
                .ok_or_else(|| anyhow!("GitHub review thread response was not an array"))?;

            for thread in threads {
                let mut comments = parse_review_thread_comments(&thread["comments"]["nodes"]);
                let mut has_more_comments = thread["comments"]["pageInfo"]["hasNextPage"]
                    .as_bool()
                    .unwrap_or(false);
                let mut comment_cursor = thread["comments"]["pageInfo"]["endCursor"]
                    .as_str()
                    .map(str::to_string);
                while has_more_comments {
                    let current_cursor = comment_cursor.clone().ok_or_else(|| {
                        anyhow!("GitHub review comment pagination omitted its end cursor")
                    })?;
                    let page = self
                        .fetch_review_thread_comment_page(
                            thread["id"].as_str().unwrap_or(""),
                            &current_cursor,
                        )
                        .await?;
                    comments.extend(parse_review_thread_comments(&page["nodes"]));
                    has_more_comments = page["pageInfo"]["hasNextPage"].as_bool().unwrap_or(false);
                    let next_cursor = page["pageInfo"]["endCursor"].as_str().map(str::to_string);
                    if has_more_comments && next_cursor == comment_cursor {
                        return Err(anyhow!("GitHub review comment pagination did not advance"));
                    }
                    comment_cursor = next_cursor;
                }

                result.push(GitHubPullReviewThread {
                    id: thread["id"].as_str().unwrap_or("").to_string(),
                    path: thread["path"].as_str().unwrap_or("").to_string(),
                    is_resolved: thread["isResolved"].as_bool().unwrap_or(false),
                    is_outdated: thread["isOutdated"].as_bool().unwrap_or(false),
                    comments,
                });
            }

            let page_info = &connection["pageInfo"];
            if !page_info["hasNextPage"].as_bool().unwrap_or(false) {
                break;
            }
            let next_cursor = page_info["endCursor"].as_str().map(str::to_string);
            if next_cursor.is_none() || next_cursor == cursor {
                return Err(anyhow!("GitHub review thread pagination did not advance"));
            }
            cursor = next_cursor;
        }
        Ok(result)
    }

    async fn fetch_review_thread_comment_page(
        &self,
        thread_id: &str,
        cursor: &str,
    ) -> Result<Value> {
        let value = self
            .post_json_with_headers(
                "/graphql",
                &json!({
                    "query": r#"query PatchHiveReviewThreadComments($id: ID!, $cursor: String!) {
                      node(id: $id) {
                        ... on PullRequestReviewThread {
                          comments(first: 100, after: $cursor) {
                            pageInfo { hasNextPage endCursor }
                            nodes { id body url createdAt author { login } }
                          }
                        }
                      }
                    }"#,
                    "variables": { "id": thread_id, "cursor": cursor },
                }),
                "application/vnd.github+json",
            )
            .await?;
        graphql_result(&value)?;
        Ok(value["data"]["node"]["comments"].clone())
    }

    /// Convert an open pull request back to draft.
    ///
    /// GitHub's REST API only accepts `draft` when a pull request is created,
    /// so demoting one afterwards requires the GraphQL mutation. Products need
    /// this when new evidence invalidates a change that is already published as
    /// ready for review.
    ///
    /// Returns whether the pull request is a draft once the call completes, and
    /// is a no-op when it already is.
    pub async fn convert_pull_request_to_draft(&self, repo: &str, pr_number: i64) -> Result<bool> {
        validate_repo(repo)?;
        let (owner, name) = split_repo(repo)?;

        let lookup = self
            .post_json_with_headers(
                "/graphql",
                &json!({
                    "query": "query PatchHivePullRequestId($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { id isDraft } } }",
                    "variables": { "owner": owner, "name": name, "number": pr_number },
                }),
                "application/vnd.github+json",
            )
            .await?;
        graphql_result(&lookup)?;

        let pull_request = &lookup["data"]["repository"]["pullRequest"];
        if pull_request["isDraft"].as_bool().unwrap_or(false) {
            return Ok(true);
        }
        let node_id = pull_request["id"]
            .as_str()
            .ok_or_else(|| anyhow!("GitHub did not return a pull request node ID"))?;

        emergency_stop::check()?;
        let mutation = self
            .post_json_with_headers(
                "/graphql",
                &json!({
                    "query": "mutation PatchHiveConvertToDraft($id: ID!) { convertPullRequestToDraft(input: { pullRequestId: $id }) { pullRequest { isDraft } } }",
                    "variables": { "id": node_id },
                }),
                "application/vnd.github+json",
            )
            .await?;
        graphql_result(&mutation)?;

        Ok(
            mutation["data"]["convertPullRequestToDraft"]["pullRequest"]["isDraft"]
                .as_bool()
                .unwrap_or(false),
        )
    }

    pub async fn create_check_run(
        &self,
        repo: &str,
        request: GitHubCheckRunRequest,
    ) -> Result<GitHubCheckRunResult> {
        emergency_stop::check()?;
        validate_repo(repo)?;
        let body = json!({
            "name": request.name,
            "head_sha": request.head_sha,
            "status": "completed",
            "conclusion": request.conclusion,
            "external_id": if request.external_id.trim().is_empty() { Value::Null } else { json!(request.external_id) },
            "details_url": request.details_url,
            "output": {
                "title": request.title,
                "summary": request.summary,
                "text": request.text,
            }
        });

        let value = self
            .post_json(&format!("/repos/{repo}/check-runs"), &body)
            .await?;
        Ok(GitHubCheckRunResult {
            html_url: value["html_url"].as_str().unwrap_or("").to_string(),
            api_url: value["url"].as_str().unwrap_or("").to_string(),
        })
    }

    pub async fn create_commit_status(
        &self,
        repo: &str,
        request: GitHubCommitStatusRequest,
    ) -> Result<GitHubCommitStatusResult> {
        emergency_stop::check()?;
        validate_repo(repo)?;
        let body = json!({
            "state": request.state,
            "context": request.context,
            "description": request.description,
            "target_url": request.target_url,
        });

        let value = self
            .post_json(&format!("/repos/{repo}/statuses/{}", request.sha), &body)
            .await?;
        Ok(GitHubCommitStatusResult {
            url: value["url"].as_str().unwrap_or("").to_string(),
        })
    }

    /// The account that this client writes as. GitHub refuses `GET /user` to an App
    /// installation, but answers this for every kind of token.
    async fn own_login(&self) -> Result<String> {
        let value = self
            .post_json(
                "/graphql",
                &json!({ "query": "query { viewer { login } }" }),
            )
            .await?;
        graphql_result(&value)?;
        let login = value["data"]["viewer"]["login"]
            .as_str()
            .filter(|login| !login.is_empty())
            .ok_or_else(|| anyhow!("GitHub did not say whose token this is"))?;
        let installation = self.token_required()?.starts_with("ghs_");
        Ok(if installation && !login.ends_with("[bot]") {
            format!("{login}[bot]")
        } else {
            login.into()
        })
    }

    pub async fn upsert_issue_comment(
        &self,
        repo: &str,
        issue_number: i64,
        marker: &str,
        body: &str,
    ) -> Result<GitHubManagedCommentResult> {
        validate_repo(repo)?;
        let _turn = publish_turn(&format!("{repo}#{issue_number} {marker}")).await;
        let comments = self
            .get_paginated_array(
                &format!("/repos/{repo}/issues/{issue_number}/comments"),
                &[],
                None,
            )
            .await?;

        // Anyone can copy the marker, so the author decides whose comment it is.
        let marked = |item: &Value| {
            let text = item["body"].as_str();
            text.is_some_and(|text| text.contains(marker))
        };
        let login = if comments.iter().any(marked) {
            Some(self.own_login().await?)
        } else {
            None
        };
        let own = comments.iter().find(|item| {
            let author = item["user"]["login"].as_str();
            marked(item)
                && author
                    .zip(login.as_deref())
                    .is_some_and(|(author, login)| author.eq_ignore_ascii_case(login))
        });
        if let Some(existing) = own {
            let id = existing["id"]
                .as_i64()
                .ok_or_else(|| anyhow!("Existing managed comment was missing an id"))?;
            let updated = self
                .patch_json(
                    &format!("/repos/{repo}/issues/comments/{id}"),
                    &json!({ "body": body }),
                )
                .await?;
            return Ok(GitHubManagedCommentResult {
                mode: "updated".into(),
                html_url: updated["html_url"].as_str().unwrap_or("").to_string(),
            });
        }

        emergency_stop::check()?;
        let created = self
            .post_json(
                &format!("/repos/{repo}/issues/{issue_number}/comments"),
                &json!({ "body": body }),
            )
            .await?;
        Ok(GitHubManagedCommentResult {
            mode: "created".into(),
            html_url: created["html_url"].as_str().unwrap_or("").to_string(),
        })
    }
}

/// Wait until nobody else in this process holds the same key, ignoring case.
///
/// Webhooks for one pull request arrive side by side. Without this, two of them look for an
/// earlier report, both find none, and both post one.
pub async fn publish_turn(key: &str) -> OwnedMutexGuard<()> {
    static TURNS: Mutex<BTreeMap<String, Weak<AsyncMutex<()>>>> = Mutex::new(BTreeMap::new());
    let turn = {
        let mut turns = TURNS.lock().unwrap_or_else(PoisonError::into_inner);
        turns.retain(|_, turn| turn.strong_count() > 0);
        let known = turns.entry(key.to_ascii_lowercase()).or_default();
        known.upgrade().unwrap_or_else(|| {
            let turn = Arc::default();
            *known = Arc::downgrade(&turn);
            turn
        })
    };
    turn.lock_owned().await
}

/// GitHub answers GraphQL failures with HTTP 200 and an `errors` array, so a
/// successful response is not a successful query.
fn graphql_result(value: &Value) -> Result<()> {
    let Some(errors) = value["errors"].as_array() else {
        return Ok(());
    };
    if errors.is_empty() {
        return Ok(());
    }
    let messages = errors
        .iter()
        .filter_map(|error| error["message"].as_str())
        .collect::<Vec<_>>()
        .join("; ");
    Err(anyhow!("GitHub GraphQL error: {messages}"))
}

fn parse_review_thread_comments(value: &Value) -> Vec<GitHubPullReviewThreadComment> {
    value
        .as_array()
        .map(|comments| {
            comments
                .iter()
                .map(|comment| GitHubPullReviewThreadComment {
                    id: comment["id"].as_str().unwrap_or("").to_string(),
                    body: comment["body"].as_str().unwrap_or("").to_string(),
                    url: comment["url"].as_str().unwrap_or("").to_string(),
                    created_at: comment["createdAt"].as_str().unwrap_or("").to_string(),
                    author_login: comment["author"]["login"]
                        .as_str()
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn whole_number(value: &Value) -> Option<u32> {
    value.as_u64()?.try_into().ok()
}

fn validate_repo(repo: &str) -> Result<()> {
    let (owner, name) = split_repo(repo)?;
    if !valid_repo_segment(owner) || !valid_repo_segment(name) {
        return Err(anyhow!("Repository must be a safe owner/name string"));
    }
    Ok(())
}

fn valid_repo_segment(segment: &str) -> bool {
    !segment.trim().is_empty()
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn split_repo(repo: &str) -> Result<(&str, &str)> {
    let mut parts = repo.split('/');
    let owner = parts
        .next()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| anyhow!("Repository owner was missing"))?;
    let name = parts
        .next()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| anyhow!("Repository name was missing"))?;

    if parts.next().is_some() {
        return Err(anyhow!("Repository must be in owner/name format"));
    }

    Ok((owner, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_repo_accepts_safe_owner_and_name() {
        assert!(validate_repo("patchhive/repo.reaper_1").is_ok());
    }

    #[test]
    fn validate_repo_rejects_extra_segments() {
        let error = validate_repo("patchhive/repo/extra").expect_err("repo should be invalid");
        assert!(error.to_string().contains("owner/name"));
    }

    #[test]
    fn validate_repo_rejects_unsafe_segments() {
        let error = validate_repo("patchhive/repo?bad").expect_err("repo should be invalid");
        assert!(error.to_string().contains("safe owner/name"));
    }
}
