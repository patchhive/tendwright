// rules.rs — Which rules a review follows

use axum::http::StatusCode;
use patchhive_trust_gate_engine::rules::merge_rules;

use crate::models::RepoRuleSet;

use super::types::{api_error, ApiError};

pub fn resolve_rules(repo: &str, incoming: Option<RepoRuleSet>) -> Result<RepoRuleSet, ApiError> {
    let saved = crate::db::get_rules(repo)
        .map_err(|err| api_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    let mut rules = apply_request(saved, incoming);
    rules.repo = repo.to_string();
    Ok(rules)
}

/// Rules in a request add to the saved rules, or to the defaults when none are saved.
fn apply_request(saved: Option<RepoRuleSet>, incoming: Option<RepoRuleSet>) -> RepoRuleSet {
    let floor = saved.unwrap_or_default();
    match incoming {
        Some(incoming) => merge_rules(floor, incoming),
        None => floor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_cannot_remove_the_default_rules() {
        let empty = RepoRuleSet {
            blocked_paths: vec!["only/this".into()],
            warn_paths: Vec::new(),
            require_test_for_paths: Vec::new(),
            suspicious_terms: Vec::new(),
            blocked_terms: Vec::new(),
            max_files: u32::MAX,
            max_additions: 1,
            max_deletions: u32::MAX,
            ..RepoRuleSet::default()
        };
        let defaults = RepoRuleSet::default();
        let rules = apply_request(None, Some(empty));

        assert!(!defaults.blocked_terms.is_empty() && !defaults.blocked_paths.is_empty());
        assert_eq!(rules.blocked_terms, defaults.blocked_terms);
        assert_eq!(rules.warn_paths, defaults.warn_paths);
        assert!(rules.blocked_paths.starts_with(&defaults.blocked_paths));
        assert!(rules.blocked_paths.contains(&"only/this".to_string()));
        assert_eq!(rules.max_files, defaults.max_files);
        assert_eq!(rules.max_deletions, defaults.max_deletions);
        assert_eq!(rules.max_additions, 1);
    }
}
