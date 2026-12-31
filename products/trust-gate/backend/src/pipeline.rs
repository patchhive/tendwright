// pipeline.rs — TrustGate pipeline (modular)

mod github;
mod routes;
mod rules;
pub mod types;

pub use routes::{
    capabilities, github_webhook, history, history_detail, review, review_github_pr,
    reviewed_changes, rule_packs, runs, unique_repos,
};
