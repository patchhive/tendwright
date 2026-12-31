//! What the first-run screen needs besides the key: saving the GitHub token. Only someone
//! signed in to Tendwright reaches these routes.

use std::sync::Arc;

use axum::{extract::State, http::StatusCode, Json};
use patchhive_product_core::github_auth;
use serde::{Deserialize, Serialize};

use crate::{models::ErrorResponse, state::AppState};

#[derive(Serialize)]
pub struct GitHubConnection {
    /// A token is there. It may still be refused by GitHub.
    configured: bool,
    /// The token is set where the server is started, so the page cannot change it.
    fixed: bool,
    /// Who GitHub says the token belongs to, once checked.
    login: Option<String>,
}

#[derive(Deserialize)]
pub struct GitHubToken {
    token: String,
}

type Refusal = (StatusCode, Json<ErrorResponse>);

fn refusal(status: StatusCode, error: &'static str, message: impl Into<String>) -> Refusal {
    let message = message.into();
    (status, Json(ErrorResponse { error, message }))
}

pub async fn github() -> Json<GitHubConnection> {
    let login = match github_auth::github_token_configured() {
        true => github_auth::verify_github_token(&reqwest::Client::new())
            .await
            .ok()
            .map(|identity| identity.login),
        false => None,
    };
    Json(GitHubConnection {
        configured: github_auth::github_token_configured(),
        fixed: github_auth::github_read_token_is_fixed(),
        login,
    })
}

/// Save a token that GitHub accepts. A refused one is never saved.
pub async fn save_github(
    State(state): State<Arc<AppState>>,
    Json(body): Json<GitHubToken>,
) -> Result<Json<GitHubConnection>, Refusal> {
    if github_auth::github_read_token_is_fixed() {
        return Err(refusal(
            StatusCode::CONFLICT,
            "github-token-fixed",
            "This server is started with PATCHHIVE_GITHUB_TOKEN_RO. Change the token there.",
        ));
    }
    let token = body.token.trim();
    let identity = github_auth::verify_github_token_value(&reqwest::Client::new(), token)
        .await
        .map_err(|error| {
            tracing::warn!("A GitHub token from the setup page was not saved: {error:#}");
            let refused = error.to_string().contains("HTTP 401");
            refusal(
                StatusCode::BAD_REQUEST,
                "github-token-refused",
                match refused {
                    true => "GitHub did not accept this token. It may be mistyped or expired.",
                    false => "GitHub could not check this token just now. Try again in a moment.",
                },
            )
        })?;
    github_auth::save_github_read_token(token).map_err(|error| {
        tracing::error!("Could not save the GitHub token: {error:#}");
        refusal(
            StatusCode::INTERNAL_SERVER_ERROR,
            "github-token-not-saved",
            "GitHub accepted the token, but the server could not save it. See its log.",
        )
    })?;
    crate::products::recheck_settings(&state.config).await;
    Ok(Json(GitHubConnection {
        configured: true,
        fixed: false,
        login: Some(identity.login),
    }))
}
