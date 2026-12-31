//! The rules and reviews of the built-in review. With a TrustGate configured, both live there.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get},
    Json, Router,
};
use patchhive_product_core::{scope_policy::normalize_repo_name, trust_gate::trust_gate_url};
use patchhive_trust_gate_engine::{
    models::{RepoRuleSet, ReviewResult},
    rules::build_rule_packs,
    store,
};
use serde_json::{json, Value};

use crate::{
    db::{save, wait_for_conn},
    state::AppState,
};

type Answer<T> = Result<Json<T>, (StatusCode, Json<Value>)>;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/review-rules", get(list).post(save_rules))
        .route("/review-rules/{*repo}", delete(remove))
        .route("/release-reviews/{id}", get(review))
}

fn refuse(status: StatusCode, message: impl Into<String>) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": message.into() })))
}

fn broken(error: anyhow::Error) -> (StatusCode, Json<Value>) {
    refuse(StatusCode::INTERNAL_SERVER_ERROR, format!("{error:#}"))
}

/// The repository's name, unless TrustGate is the one that needs to know.
fn ruled_here(repo: &str) -> Result<String, (StatusCode, Json<Value>)> {
    if trust_gate_url().is_some() {
        let message = "TrustGate reviews every patch here, so change its rules in TrustGate.";
        return Err(refuse(StatusCode::CONFLICT, message));
    }
    normalize_repo_name(repo)
        .ok_or_else(|| refuse(StatusCode::BAD_REQUEST, "Rules need an owner/repo name."))
}

async fn list(State(_): State<AppState>) -> Answer<Value> {
    let conn = wait_for_conn().await.map_err(broken)?;
    Ok(Json(json!({
        "in_use": trust_gate_url().is_none(),
        "rules": store::list_rules(&conn).map_err(broken)?,
        "defaults": RepoRuleSet::default(),
        "packs": build_rule_packs(),
    })))
}

async fn save_rules(
    State(_): State<AppState>,
    Json(mut rules): Json<RepoRuleSet>,
) -> Answer<Value> {
    let repo = ruled_here(&rules.repo)?;
    rules.repo = repo.clone();
    let keep = || store::save_rules(&*crate::db::get_conn()?, &repo, &rules);
    save("review rules", keep).await.map_err(broken)?;
    Ok(Json(json!({ "ok": true, "repo": repo })))
}

async fn remove(State(_): State<AppState>, Path(repo): Path<String>) -> Answer<Value> {
    let repo = ruled_here(&repo)?;
    let forget = || store::delete_rules(&*crate::db::get_conn()?, &repo);
    save("the removal of review rules", forget)
        .await
        .map_err(broken)?;
    Ok(Json(json!({ "ok": true })))
}

async fn review(State(_): State<AppState>, Path(id): Path<String>) -> Answer<ReviewResult> {
    let conn = wait_for_conn().await.map_err(broken)?;
    let review = store::get_review(&conn, &id).map_err(broken)?;
    review
        .map(Json)
        .ok_or_else(|| refuse(StatusCode::NOT_FOUND, "There is no such review."))
}
