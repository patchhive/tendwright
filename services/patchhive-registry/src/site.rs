//! What every page of the registry's own site shares. The pages work without JavaScript.

use std::sync::Arc;

use axum::{
    http::{
        header::{
            HeaderName, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY,
            X_CONTENT_TYPE_OPTIONS,
        },
        StatusCode,
    },
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use patchhive_product_core::github_api::github_api_base;

use crate::state::AppState;

const STYLE: &str = include_str!("../assets/site.css");
const ICON: &[u8] = include_bytes!("../assets/tendwright-icon.webp");

pub fn router() -> Router<Arc<AppState>> {
    let asset = |kind: &'static str, content: &'static [u8]| {
        let headers = [
            (CONTENT_TYPE, kind),
            (CACHE_CONTROL, "public, max-age=3600"),
        ];
        get(move || async move { (headers, content) })
    };
    Router::new()
        .route(
            "/site.css",
            asset("text/css; charset=utf-8", STYLE.as_bytes()),
        )
        .route("/icon.webp", asset("image/webp", ICON))
}

/// Where people see GitHub. A test puts its own GitHub in place of both this and the API.
pub fn github_web_base() -> &'static str {
    match github_api_base() {
        "https://api.github.com" => "https://github.com",
        test => test,
    }
}

/// `body` is HTML: put anything from outside through [`escape`] first.
pub fn page(status: StatusCode, title: &str, body: &str) -> Response {
    let title = escape(title);
    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} · Tendwright registry</title>
<link rel="icon" type="image/webp" href="/icon.webp">
<link rel="stylesheet" href="/site.css">
</head>
<body>
<header>
<a class="brand" href="/"><img src="/icon.webp" alt="" width="44" height="42"><span>Tendwright <b>registry</b></span></a>
<nav aria-label="Site"><a href="/activity">Activity</a> <a href="/statistics">Statistics</a> <a href="/milestones">Milestones</a> <a href="/opt-out">Opt out</a> <a href="https://github.com/patchhive/tendwright">Source</a></nav>
</header>
<main>
<h1>{title}</h1>
{body}
</main>
<footer>Run by PatchHive, which makes Tendwright.</footer>
</body>
</html>
"#
    );
    // `form-action` also covers where a form's answer sends the browser, which is GitHub.
    let policy = format!(
        "default-src 'none'; style-src 'self'; img-src 'self'; form-action 'self' {}; \
         frame-ancestors 'none'; base-uri 'none'",
        github_web_base()
    );
    let headers = [
        (CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
        (CONTENT_SECURITY_POLICY, policy),
        (X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        // With `no-referrer`, browsers would hide where a form came from, also from this site.
        (REFERRER_POLICY, "same-origin".into()),
        (CACHE_CONTROL, "no-store".into()),
        (
            HeaderName::from_static("cross-origin-opener-policy"),
            "same-origin".into(),
        ),
    ];
    (status, headers, html).into_response()
}

pub fn escape(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            '"' => safe.push_str("&quot;"),
            '\'' => safe.push_str("&#39;"),
            _ => safe.push(letter),
        }
    }
    safe
}
