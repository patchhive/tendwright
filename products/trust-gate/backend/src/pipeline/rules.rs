// rules.rs — Which rules a review follows

use axum::http::StatusCode;
use patchhive_trust_gate_engine::rules::merge_rules;

use crate::models::RepoRuleSet;

use super::types::{api_error, ApiError};

pub fn resolve_rules(repo: &str, incoming: Option<RepoRuleSet>) -> Result<RepoRuleSet, ApiError> {
    let saved = crate::db::get_rules(repo)
        .map_err(|err| api_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    let mut rules = match (saved, incoming) {
        (Some(saved), Some(incoming)) => merge_rules(saved, incoming),
        (Some(saved), None) => saved,
        (None, Some(incoming)) => incoming,
        (None, None) => RepoRuleSet::default(),
    };

    rules.repo = repo.to_string();
    Ok(rules)
}
