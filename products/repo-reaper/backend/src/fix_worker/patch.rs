// patch.rs — Patch application, self-heal, and PR publishing

use anyhow::Result as AnyhowResult;
use patchhive_product_core::write_authorization::{PrBudget, ValidatedChange};
use serde::Serialize;
use serde_json::{json, Value};

use crate::agents::{agent_patch_retry, GeneratedPatchResponse};
use crate::db::save;
use crate::git_ops::{apply_patch, git_commit_push};
use crate::github::{gh_default_branch, gh_post};
use crate::recovery::{self, Publication};
use crate::state::AgentConfig;

use super::sse::alog;
use super::types::{FixAgents, IssueScope, Tx};

fn pr_test_status(test: &crate::git_ops::TestResult) -> &'static str {
    match test.status {
        patchhive_product_core::validation::TestExecutionStatus::Passed => "✅ Passed",
        patchhive_product_core::validation::TestExecutionStatus::Failed => {
            "⚠️ Failed; review required"
        }
        patchhive_product_core::validation::TestExecutionStatus::Disabled => {
            "⚠️ Not verified — test execution is disabled; review required"
        }
        patchhive_product_core::validation::TestExecutionStatus::Skipped => {
            "⚠️ Not verified — tests were skipped or unavailable; review required"
        }
    }
}

pub struct PatchSelfHealInput<'a> {
    pub issue: &'a Value,
    pub scope: &'a IssueScope,
    pub reaper: &'a AgentConfig,
    pub codebase: &'a str,
    pub enriched_issue_ctx: &'a str,
    pub result: GeneratedPatchResponse,
}

pub async fn apply_patch_with_self_heal(
    http: &reqwest::Client,
    tx: &Tx,
    input: PatchSelfHealInput<'_>,
    cost: &mut f64,
) -> std::result::Result<GeneratedPatchResponse, String> {
    let PatchSelfHealInput {
        issue,
        scope,
        reaper,
        codebase,
        enriched_issue_ctx,
        mut result,
    } = input;
    let patch_str = result.patch.as_deref().unwrap_or("").to_string();
    let (mut applied, apply_err) = apply_patch(&scope.work_path, &patch_str).await;
    let mut final_apply_err = apply_err.trim().to_string();

    if !applied {
        let _ = tx
            .send(alog(reaper, "Apply failed — self-healing…", "warn"))
            .await;
        match agent_patch_retry(
            http,
            issue["title"].as_str().unwrap_or(""),
            issue["body"].as_str().unwrap_or(""),
            codebase,
            &patch_str,
            &format!("git apply error:\n{apply_err}\n\n{enriched_issue_ctx}"),
            reaper,
        )
        .await
        {
            Ok((retry_result, retry_cost)) => {
                *cost += retry_cost;
                if let Some(retry_patch) = retry_result.patch.as_deref() {
                    let (ok, err) = apply_patch(&scope.work_path, retry_patch).await;
                    if ok {
                        result.explanation = retry_result.explanation;
                        result.files_changed = retry_result.files_changed;
                        result.patch = retry_result.patch;
                        applied = true;
                        final_apply_err.clear();
                        let _ = tx.send(alog(reaper, "Self-healed ✓", "success")).await;
                    } else {
                        final_apply_err = err.trim().to_string();
                        let _ = tx
                            .send(alog(
                                reaper,
                                &format!("Self-heal apply failed: {err}"),
                                "warn",
                            ))
                            .await;
                    }
                } else {
                    final_apply_err = "self-heal returned no patch".to_string();
                }
            }
            Err(e) => {
                final_apply_err = if final_apply_err.is_empty() {
                    format!("self-heal error: {e}")
                } else {
                    format!("initial git apply error: {final_apply_err}; self-heal error: {e}")
                };
            }
        }
    }

    if !applied {
        let _ = tx
            .send(alog(reaper, "Cannot apply patch — skipping", "error"))
            .await;
        let reason = if final_apply_err.is_empty() {
            "git apply failed without stderr".to_string()
        } else {
            format!("git apply failed: {final_apply_err}")
        };
        return Err(reason);
    }

    Ok(result)
}

pub struct PullRequestPublishInput<'a> {
    pub run_id: &'a str,
    pub attempt_id: &'a str,
    pub issue: &'a Value,
    pub scope: &'a IssueScope,
    pub agents: &'a FixAgents,
    pub bot_token: &'a str,
    pub bot_user: &'a str,
    pub result: &'a GeneratedPatchResponse,
    pub smith_note: &'a str,
    /// The validation evidence for this change. The draft decision is derived
    /// from it here; callers cannot pass a draft flag of their own.
    pub change: &'a ValidatedChange<&'a crate::git_ops::TestResult>,
    /// Exact staged diff authorized after validation. Publication refuses any
    /// staged change that is not byte-for-byte identical.
    pub reviewed_diff: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PrReservationCommitOutcome {
    NotConfigured,
    Committed {
        #[serde(skip_serializing_if = "Option::is_none")]
        local_record_error: Option<String>,
    },
    Pending {
        reservation_id: String,
        error: String,
        durable_retry_recorded: bool,
    },
}

pub struct PublishedPullRequest {
    pub pr: Value,
    pub number: i64,
    pub reservation_commit: PrReservationCommitOutcome,
}

/// The one place RepoReaper creates a pull request.
///
/// Publication requires validation evidence and a budget outcome from
/// [`patchhive_product_core::write_authorization::request_pr_budget`], and the
/// reservation is settled here where the pull request URL is known. Do not add
/// a second `POST /repos/{repo}/pulls` call site; route new delivery shapes
/// through this function instead.
pub async fn publish_pull_request(
    http: &reqwest::Client,
    input: PullRequestPublishInput<'_>,
    budget: PrBudget,
) -> AnyhowResult<PublishedPullRequest> {
    let PullRequestPublishInput {
        run_id,
        attempt_id,
        issue,
        scope,
        agents,
        bot_token,
        bot_user,
        result,
        smith_note,
        change,
        reviewed_diff,
    } = input;
    if let Some(reason) = crate::db::github_write_refusal(http, &scope.repo).await {
        return Err(anyhow::anyhow!(reason));
    }
    let confidence = change.confidence();
    let test = *change.payload();
    let mut budget_guard = match budget {
        PrBudget::Granted(guard) => Some(guard),
        PrBudget::Unconfigured => None,
        PrBudget::Denied(response) => {
            return Err(anyhow::anyhow!(
                "HiveCore refused pull request capacity: {}",
                response.reason
            ))
        }
    };
    // Written down before anything reaches GitHub, for whoever has to look for it later.
    let publication = Publication {
        attempt_id: attempt_id.into(),
        run_id: run_id.into(),
        repo: scope.repo.clone(),
        bot: bot_user.into(),
        branch: scope.branch.clone(),
        reservation_id: budget_guard
            .as_ref()
            .map(|guard| guard.reservation_id().to_string()),
        started_at: chrono::Utc::now(),
    };
    let what = format!("the attempt to publish for {}", scope.repo);
    save(&what, || recovery::begin(&publication)).await?;
    if let Some(guard) = budget_guard.as_mut() {
        if let Err(error) = guard.begin_publication().await {
            let _ = save(&what, || recovery::settle(attempt_id)).await;
            return Err(error);
        }
    }
    let commit_msg = format!(
        "fix: {} (closes #{})",
        issue["title"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(72)
            .collect::<String>(),
        scope.issue_num,
    );
    if let Err(error) = git_commit_push(
        &scope.work_path,
        &scope.branch,
        &commit_msg,
        Some(bot_user),
        Some(bot_token),
        reviewed_diff,
    )
    .await
    {
        // No branch reached GitHub, so no pull request can exist.
        if let Some(guard) = budget_guard {
            if let Err(release_error) = guard.release("Commit or push failed.").await {
                tracing::warn!("could not release PR reservation: {release_error:#}");
            }
        }
        let _ = save(&what, || recovery::settle(attempt_id)).await;
        return Err(error);
    }

    let files_md = result
        .files_changed
        .iter()
        .map(|path| format!("- `{path}`"))
        .collect::<Vec<_>>()
        .join("\n");

    let pr_body = format!(
        "## 🔱 Reaping #{}: {}\n\n\
        ### What changed\n{}\n\n\
        **Reaper confidence:** {confidence}/100\n\n\
        ### Files targeted\n{files_md}\n\n\
        ### Fixability Score\n**{}/100** — {}\n\n\
        {smith_note}\n\n\
        ### Tests\n{}\n\n\
        ---\n\
        Generated autonomously by **RepoReaper by [PatchHive](https://github.com/patchhive)**.\n\
        Closes #{}.\n\n\
        ⚖ Judge: {} · ⚔ Reaper: {} · ⬢ Smith: {} · 🔒 Gatekeeper: {}\n\n\
        *RepoReaper by [PatchHive](https://github.com/patchhive)*",
        scope.issue_num,
        issue["title"].as_str().unwrap_or(""),
        result.explanation,
        issue["fixability_score"].as_i64().unwrap_or(50),
        issue["fixability_reason"].as_str().unwrap_or(""),
        pr_test_status(test),
        scope.issue_num,
        agents
            .judge
            .as_ref()
            .map(|judge| judge.name.as_str())
            .unwrap_or("none"),
        agents.reaper.name,
        agents
            .smith
            .as_ref()
            .map(|smith| smith.name.as_str())
            .unwrap_or("none"),
        agents.gatekeeper.name,
    );

    let base_branch = gh_default_branch(http, &scope.repo, Some(bot_token))
        .await
        .unwrap_or_else(|| "main".to_string());
    let pr = match gh_post(
        http,
        &format!("/repos/{}/pulls", scope.repo),
        &json!({
            "title": commit_msg,
            "body": pr_body,
            "head": format!("{bot_user}:{}", scope.branch),
            "base": base_branch,
            // Derived from recorded validation, never supplied by a caller.
            "draft": change.requires_draft(),
        }),
        Some(bot_token),
    )
    .await
    {
        Ok(pr) => pr,
        Err(error) => {
            match recovery::find_after_error(http, &publication, Some(bot_token), &error).await {
                Ok(Some(pr)) => pr,
                Ok(None) => {
                    if let Some(guard) = budget_guard {
                        if let Err(error) = guard.release("GitHub PR creation failed.").await {
                            tracing::warn!("could not release PR reservation: {error:#}");
                        }
                    }
                    recovery::discard_branch(http, &publication, Some(bot_token)).await;
                    let _ = save(&what, || recovery::settle(attempt_id)).await;
                    return Err(error);
                }
                Err(unknown) => {
                    // The slot stays taken until it is known.
                    let _ = save(&what, || recovery::lose(attempt_id)).await;
                    return Err(unknown.into());
                }
            }
        }
    };

    let reservation_commit = if let Some(guard) = budget_guard {
        let pr_url = &recovery::pull_url(&scope.repo, &pr);
        let reservation_id = guard.reservation_id().to_string();
        let pending_record =
            crate::db::record_pr_reservation_commit_pending(&reservation_id, pr_url);
        match guard.commit(pr_url).await {
            Ok(()) => PrReservationCommitOutcome::Committed {
                local_record_error: crate::db::record_pr_reservation_committed(
                    &reservation_id,
                    pr_url,
                )
                .err()
                .map(|error| error.to_string()),
            },
            Err(error) => {
                let error = error.to_string();
                let retry_recorded = pending_record.is_ok();
                if retry_recorded {
                    if let Err(record_error) = crate::db::record_pr_reservation_commit_failure(
                        &reservation_id,
                        pr_url,
                        &error,
                    ) {
                        tracing::error!(
                            reservation_id,
                            "could not update durable PR commit retry evidence: {record_error:#}"
                        );
                    }
                }
                tracing::error!(
                    reservation_id,
                    pr_url,
                    retry_recorded,
                    "PR exists but HiveCore commit acknowledgement is uncertain: {error}"
                );
                PrReservationCommitOutcome::Pending {
                    reservation_id,
                    error,
                    durable_retry_recorded: retry_recorded,
                }
            }
        }
    } else {
        PrReservationCommitOutcome::NotConfigured
    };

    Ok(PublishedPullRequest {
        number: pr["number"].as_i64().unwrap_or(0),
        pr,
        reservation_commit,
    })
}

#[cfg(test)]
mod tests {
    /// Blank out `#[cfg(test)]` modules, preserving line numbering and any
    /// production code that follows them.
    ///
    /// Truncating at the attribute instead would hide a call site written
    /// below a test module, which is exactly the kind of blind spot this
    /// guard exists to prevent.
    fn strip_test_modules(source: &str) -> String {
        let mut output = source.to_string();
        while let Some(start) = output.find("#[cfg(test)]") {
            let Some(open) = output[start..].find('{').map(|offset| start + offset) else {
                output.replace_range(start.., "");
                break;
            };
            let mut depth = 0usize;
            let mut end = None;
            for (offset, character) in output[open..].char_indices() {
                match character {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(open + offset + 1);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let end = end.unwrap_or(output.len());
            let blanked = output[start..end]
                .chars()
                .map(|character| if character == '\n' { '\n' } else { ' ' })
                .collect::<String>();
            output.replace_range(start..end, &blanked);
        }
        output
    }

    /// RepoReaper's write gates are only as good as the number of places that
    /// can open a pull request. A previous webhook path reimplemented the flow
    /// and shipped unvalidated, ready-for-review pull requests because it never
    /// touched `publish_pull_request`. Adding a second creation site must fail
    /// here rather than in production.
    #[test]
    fn pull_request_creation_has_exactly_one_call_site() {
        let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut creation_sites = Vec::new();
        let mut draft_flags = Vec::new();

        let mut pending = vec![source_root];
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(&dir).expect("readable source directory") {
                let path = entry.expect("readable entry").path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
                    continue;
                }
                let file = std::fs::read_to_string(&path).expect("readable source file");
                let source = strip_test_modules(&file);
                for (index, line) in source.lines().enumerate() {
                    let location = format!("{}:{}", path.display(), index + 1);
                    if line.contains("gh_post(") && source.contains("/pulls") {
                        // Narrow to the actual creation call rather than any
                        // POST in a file that also mentions the pulls API.
                        if source
                            .lines()
                            .skip(index)
                            .take(6)
                            .any(|following| following.contains("/pulls"))
                        {
                            creation_sites.push(location.clone());
                        }
                    }
                    if line.contains("\"draft\":") && !line.contains("requires_draft()") {
                        draft_flags.push(location);
                    }
                }
            }
        }

        assert_eq!(
            creation_sites.len(),
            1,
            "pull request creation must stay behind publish_pull_request; found: {creation_sites:?}"
        );
        assert!(
            draft_flags.iter().all(|site| site.contains("github.rs")),
            "a draft flag must be derived from validation evidence, never written literally: {draft_flags:?}"
        );
    }
}
