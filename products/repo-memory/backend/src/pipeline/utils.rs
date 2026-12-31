// utils.rs - Shared utility functions for the pipeline module

use serde_json::json;

pub fn normalize_consumer(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

pub fn normalize_disposition(value: &str) -> &str {
    match value.trim().to_ascii_lowercase().as_str() {
        "policy" => "policy",
        "suppressed" => "suppressed",
        _ => "signal",
    }
}

pub fn normalize_candidate_status(value: &str) -> &str {
    match value.trim().to_ascii_lowercase().as_str() {
        "all" => "all",
        "dismissed" => "dismissed",
        "promoted" => "promoted",
        _ => "open",
    }
}

pub fn path_bucket(path: &str) -> String {
    let clean = path.trim_matches('/');
    let parts: Vec<_> = clean.split('/').take(2).collect();
    if parts.is_empty() {
        clean.to_string()
    } else {
        parts.join("/")
    }
}

pub fn tokenize_context(text: &str) -> std::collections::HashSet<String> {
    text.split(|ch: char| !ch.is_ascii_alphanumeric())
        .map(|part| part.trim().to_ascii_lowercase())
        .filter(|part| part.len() >= 3)
        .filter(|part| !STOPWORDS.contains(&part.as_str()))
        .collect()
}

pub fn internal_error(err: impl std::fmt::Display) -> super::JsonError {
    (
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        axum::Json(json!({ "error": err.to_string() })),
    )
}

pub fn internal_from_anyhow(err: anyhow::Error) -> super::JsonError {
    internal_error(err)
}

pub fn upstream_error(err: impl std::fmt::Display) -> super::JsonError {
    (
        axum::http::StatusCode::BAD_GATEWAY,
        axum::Json(json!({ "error": err.to_string() })),
    )
}

pub fn bad_request(message: &str) -> super::JsonError {
    (
        axum::http::StatusCode::BAD_REQUEST,
        axum::Json(json!({ "error": message })),
    )
}

pub fn not_found(message: &str) -> super::JsonError {
    (
        axum::http::StatusCode::NOT_FOUND,
        axum::Json(json!({ "error": message })),
    )
}

/// The one spelling RepoMemory saves and looks up. GitHub ignores case in names.
pub fn checked_repo(repo: &str) -> std::result::Result<String, super::JsonError> {
    patchhive_product_core::scope_policy::normalize_repo_name(repo)
        .ok_or_else(|| bad_request("RepoMemory expects repos in owner/repo format."))
}

pub const STOPWORDS: &[&str] = &[
    "the",
    "and",
    "for",
    "with",
    "that",
    "this",
    "from",
    "when",
    "into",
    "after",
    "before",
    "still",
    "only",
    "over",
    "have",
    "more",
    "than",
    "they",
    "them",
    "then",
    "their",
    "there",
    "should",
    "could",
    "would",
    "about",
    "around",
    "while",
    "where",
    "which",
    "issue",
    "issues",
    "path",
    "paths",
    "repo",
    "pull",
    "request",
    "closed",
    "merge",
    "merged",
    "fails",
    "failed",
    "failing",
    "failure",
    "tests",
    "test",
    "tool",
    "tools",
    "code",
    "review",
    "feature",
    "enhancement",
    "proposal",
    "proposed",
    "problem",
    "description",
    "environment",
    "steps",
    "reproduce",
    "expected",
    "actual",
    "behavior",
    "current",
    "response",
    "error",
    "errors",
    "broken",
    "crash",
    "panic",
    "regression",
    "using",
    "support",
    "added",
    "adding",
    "bug",
    "cannot",
];
