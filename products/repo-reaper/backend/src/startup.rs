use crate::db::get_conn;
use patchhive_product_core::{
    github_auth::{verify_github_write_token, REPO_REAPER_GITHUB_TOKEN_RW},
    github_permissions::GitHubPermissionProfile,
    hivecore_policy::hivecore_url,
    repo_memory::repo_memory_url,
    startup::{StartupCheck, StartupCheckLevel},
};
use reqwest::Client;

pub async fn validate_config(http: &Client) -> Vec<StartupCheck> {
    let mut results = Vec::new();
    let ai_local_url = crate::ai_local::configured_url();

    let required = [
        ("BOT_GITHUB_USER", "GitHub bot username"),
        ("BOT_GITHUB_EMAIL", "email address for the bot's commits"),
    ];
    for (key, desc) in required {
        if std::env::var(key).unwrap_or_default().trim().is_empty() {
            results.push(StartupCheck::error(format!(
                "Missing {key} ({desc}) — set in .env or Config panel"
            )));
        } else {
            results.push(StartupCheck::ok(format!("{key} is set")));
        }
    }

    if std::env::var("PROVIDER_API_KEY")
        .unwrap_or_default()
        .is_empty()
    {
        if ai_local_url.is_some() {
            results.push(StartupCheck::ok(
                "PATCHHIVE_AI_URL is set — OpenAI-compatible agents can use the local Codex/Copilot gateway",
            ));
            results.push(StartupCheck::warn(
                "No PROVIDER_API_KEY set — Anthropic, Gemini, and Groq agents still need per-agent or global keys",
            ).with_identity("provider_api_key", "partially_available"));
        } else {
            results.push(
                StartupCheck::warn("No PROVIDER_API_KEY set — each agent must carry its own key")
                    .with_identity("provider_api_key", "missing"),
            );
        }
    }

    let github_profile = GitHubPermissionProfile::AutonomousWrite;
    match verify_github_write_token(http, REPO_REAPER_GITHUB_TOKEN_RW).await {
        Ok(_) => results.push(github_profile.ready_check()),
        Err(err) => results.push(
            github_profile.validation_failed_check(err.to_string(), StartupCheckLevel::Error),
        ),
    }

    match std::env::var("REAPER_MAX_ACTIVE_WORKERS") {
        Ok(raw) => match raw.trim().parse::<usize>() {
            Ok(limit) if (1..=128).contains(&limit) => results.push(StartupCheck::ok(format!(
                "Process-wide patch/test worker capacity is {limit}"
            ))),
            _ => results.push(StartupCheck::error(
                "REAPER_MAX_ACTIVE_WORKERS must be an integer between 1 and 128",
            )),
        },
        Err(_) => results.push(StartupCheck::ok(
            "Process-wide patch/test worker capacity uses the default of 3",
        )),
    }

    if ai_local_url.is_some() {
        let status = crate::ai_local::fetch_status(http).await;
        if let Some(providers) = status["providers"].as_object() {
            let ready: Vec<String> = providers
                .iter()
                .filter(|(_, data)| {
                    data["auth"]["status"].as_str() == Some("authenticated")
                        || (data.get("auth").is_none()
                            && data["logged_in"].as_bool().unwrap_or(false))
                })
                .map(|(name, _)| name.clone())
                .collect();
            let unavailable: Vec<String> = providers
                .iter()
                .filter(|(_, data)| {
                    matches!(
                        data["auth"]["status"].as_str(),
                        Some("failed" | "not_observed")
                    )
                })
                .map(|(name, _)| name.clone())
                .collect();

            if ready.is_empty() {
                if unavailable.is_empty() {
                    results.push(StartupCheck::warn(
                        "PatchHive AI gateway is reachable, but no local providers are authenticated yet",
                    ).with_identity("ai_gateway", "no_authenticated_provider"));
                } else {
                    results.push(StartupCheck::warn(format!(
                        "PatchHive AI gateway is reachable, but authentication could not be verified for: {}",
                        unavailable.join(", ")
                    )).with_identity("ai_gateway", "authentication_unknown"));
                }
            } else {
                results.push(StartupCheck::ok(format!(
                    "PatchHive AI gateway reachable — ready providers: {}",
                    ready.join(", ")
                )));
            }
        } else if !status["ok"].as_bool().unwrap_or(false) {
            results.push(
                StartupCheck::warn(format!(
                    "PATCHHIVE_AI_URL is set, but the local AI gateway is not ready: {}",
                    status["error"].as_str().unwrap_or("unknown error")
                ))
                .with_identity("ai_gateway", "failed"),
            );
        } else {
            results.push(
                StartupCheck::warn(
                    "PATCHHIVE_AI_URL is set, but the gateway returned no provider evidence",
                )
                .with_identity("ai_gateway", "provider_evidence_missing"),
            );
        }
    }

    if repo_memory_url().is_some() {
        results.push(StartupCheck::info(
            "PATCHHIVE_REPO_MEMORY_URL is set — RepoReaper can enrich patch generation and queue FailGuard candidates when Smith rejects work",
        ));
    } else {
        results.push(StartupCheck::info(
            "RepoMemory is not configured — RepoReaper will skip automatic FailGuard candidate submission and promoted preflight constraints until PATCHHIVE_REPO_MEMORY_URL is set",
        ));
    }

    if let Some(url) = hivecore_url() {
        results.push(StartupCheck::ok(format!(
            "HiveCore repository policy and PR-budget enforcement is configured at {url}. RepoReaper will fail closed when that control plane is unavailable."
        )));
    } else {
        results.push(match crate::pr_limit::limit() {
            Ok(limit) => StartupCheck::warn(format!(
                "RepoReaper runs without HiveCore, so no central policy or budget applies. Its own limit on open pull requests for each owner is {limit} ({}).",
                crate::pr_limit::SETTING
            ))
            .with_identity("hivecore", "missing"),
            Err(error) => StartupCheck::error(error),
        });
    }

    if let Some(url) = patchhive_product_core::trust_gate::trust_gate_url() {
        results.push(StartupCheck::ok(format!(
            "TrustGate release review is configured at {url}; every generated diff must receive an explicit safe recommendation before publication."
        )));
    } else {
        results.push(match patchhive_trust_gate_engine::review::self_test() {
            Ok(()) => StartupCheck::ok(
                "RepoReaper reviews every patch itself, with TrustGate's engine and the rules saved here. Set PATCHHIVE_TRUST_GATE_URL to let a TrustGate decide instead.",
            ),
            Err(error) => StartupCheck::error(format!(
                "The built-in review does not work, so nothing can be published: {error:#}"
            )),
        });
    }

    let encryption_secret = ["REAPER_ENCRYPTION_KEY", "PATCHHIVE_ENCRYPTION_KEY"]
        .iter()
        .find_map(|name| {
            std::env::var(name)
                .ok()
                .map(|value| ((*name).to_string(), value.trim().to_string()))
                .filter(|(_, value)| !value.is_empty())
        });
    if let Some((name, secret)) = encryption_secret {
        match patchhive_product_core::secrets::validate_encryption_secret(&secret) {
            Ok(()) => results.push(StartupCheck::ok(format!(
                "{name} is configured with sufficient key material; active-team secrets can be encrypted at rest."
            ))),
            Err(error) => results.push(StartupCheck::error(format!(
                "{name} is not safe encryption key material: {error}"
            ))),
        }
    } else {
        results.push(StartupCheck::warn(
            "REAPER_ENCRYPTION_KEY or PATCHHIVE_ENCRYPTION_KEY is not set. Active agent teams can persist, but per-agent API keys and bot token overrides remain memory-only and will not survive backend restarts.",
        ).with_identity("encryption_key", "missing"));
    }

    if std::env::var("WEBHOOK_SECRET")
        .unwrap_or_default()
        .is_empty()
    {
        results.push(StartupCheck::warn(
            "WEBHOOK_SECRET is not set — the /webhook/github endpoint will reject webhook delivery until it is configured",
        ).with_identity("webhook_secret", "missing"));
    } else {
        results.push(StartupCheck::ok(
            "WEBHOOK_SECRET is set — GitHub webhook signatures will be verified",
        ));
    }

    results
}

pub async fn pr_poll_loop(http: Client) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(4 * 3600)).await;
        poll_prs(&http, None).await;
    }
}

/// Ask GitHub how our open pull requests are doing, all of them or those of one owner.
pub async fn poll_prs(http: &Client, owner: Option<&str>) {
    let prs: Vec<(i64, String, String)> = {
        let Ok(conn) = get_conn() else { return };
        conn.prepare(
            "SELECT pr_number, repo, run_id FROM repo_reaper_pr_tracking WHERE state != 'closed' AND merged = 0"
        ).ok().and_then(|mut s| {
            let mapped = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok()?;
            Some(mapped.flatten().collect())
        })
         .unwrap_or_default()
    };

    let of_owner = |repo: &str| {
        let theirs = repo.split('/').next().unwrap_or_default();
        owner.is_none_or(|owner| owner.eq_ignore_ascii_case(theirs))
    };
    for (pr_number, repo, run_id) in prs.into_iter().filter(|(_, repo, _)| of_owner(repo)) {
        let state = crate::github::gh_poll_pr(http, &repo, pr_number, None).await;
        if state["state"] == "unknown" {
            // GitHub did not say, so what we knew before still holds.
            continue;
        }
        let merged = state["merged"].as_bool().unwrap_or(false);
        let state_label = state["state"].as_str().unwrap_or("open");
        if let Ok(conn) = get_conn() {
            let _ = conn.execute(
                "UPDATE repo_reaper_pr_tracking SET state=?1, merged=?2, review_state=?3, last_checked=?4 WHERE pr_number=?5 AND repo=?6",
                rusqlite::params![
                    state_label,
                    merged as i32,
                    state["review_state"].as_str(),
                    chrono::Utc::now().to_rfc3339(),
                    pr_number, repo,
                ],
            );
        }
        if merged || state_label.eq_ignore_ascii_case("closed") {
            let release = patchhive_product_core::hivecore_policy::release_pr_slots_for_run(
                http,
                &patchhive_product_core::hivecore_policy::PrRunReleaseRequest {
                    product: "repo-reaper".into(),
                    run_id: run_id.clone(),
                    reason: format!(
                        "RepoReaper observed pull request #{pr_number} as {}.",
                        if merged { "merged" } else { "closed" }
                    ),
                },
            )
            .await;
            if let Err(error) = release {
                tracing::warn!(
                    run_id,
                    repository = repo,
                    pr_number,
                    "could not release HiveCore PR budget after closure: {error}"
                );
            }
        }
        if merged {
            let issue_number: Option<i64> = get_conn()
                .ok()
                .and_then(|conn| {
                    conn.query_row(
                        "SELECT issue_number FROM repo_reaper_issue_attempts WHERE run_id=?1 AND pr_number=?2 LIMIT 1",
                        rusqlite::params![run_id, pr_number],
                        |r| r.get(0),
                    ).ok()
                });
            let branch = format!("reaper/issue-{}", issue_number.unwrap_or(pr_number));
            crate::github::gh_delete_branch(http, &repo, &branch, None, None).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}
