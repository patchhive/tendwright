//! What must be true before a run spends anything: no AI call, comment or fork comes before it.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use patchhive_product_core::github_auth::verify_github_token_value;
use reqwest::Client;

use crate::{
    fix_worker::{pick_fix_agents, FixAgentPools},
    github::repo_reaper_github_token,
    review,
    state::AgentConfig,
};

/// Why a hunt could not publish what it finds, if so.
pub async fn hunt_refusal(http: &Client, team: &FixAgentPools) -> Option<String> {
    let team_is_complete = pick_fix_agents(
        0,
        &team.judges,
        &team.reapers,
        &team.smiths,
        &team.gatekeepers,
    );
    if let Err(missing) = team_is_complete {
        return Some(format!("Nothing was started, because {missing}."));
    }
    refusal(http, &team.reapers).await
}

/// Why these agents could not publish a patch, if so.
pub async fn refusal(http: &Client, reapers: &[AgentConfig]) -> Option<String> {
    let error = check(http, reapers).await.err()?;
    Some(format!(
        "Nothing was started, because a patch could not be published: {error:#}"
    ))
}

async fn check(http: &Client, reapers: &[AgentConfig]) -> Result<()> {
    let set = |value: &str| !value.trim().is_empty();
    let env = |key: &str| std::env::var(key).unwrap_or_default();
    anyhow::ensure!(
        set(&env("BOT_GITHUB_EMAIL")),
        "BOT_GITHUB_EMAIL is not set, and Git needs it for a commit"
    );
    let mut tokens = BTreeSet::new();
    for reaper in reapers {
        let user = reaper.bot_user.clone().unwrap_or_default();
        anyhow::ensure!(
            set(&user) || set(&env("BOT_GITHUB_USER")),
            "BOT_GITHUB_USER is not set"
        );
        let own = reaper.bot_token.clone().filter(|token| set(token));
        let token = own.or_else(repo_reaper_github_token);
        tokens.insert(token.context("there is no GitHub token that can write")?);
    }
    for token in tokens {
        verify_github_token_value(http, token.trim())
            .await
            .context("GitHub does not accept the write token")?;
    }
    review::prove_possible(http)
        .await
        .context("no review is possible now")
}
