//! What every page of the registry's own site shares. The pages work without JavaScript.

use std::sync::Arc;

use axum::{
    extract::Form,
    http::{
        header::{
            HeaderName, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, COOKIE,
            REFERRER_POLICY, SET_COOKIE, X_CONTENT_TYPE_OPTIONS,
        },
        HeaderMap, StatusCode,
    },
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Router,
};
use patchhive_product_core::github_api::github_api_base;
use serde::Deserialize;

use crate::state::AppState;

const STYLE: &str = include_str!("../assets/site.css");
const ICON: &[u8] = include_bytes!("../assets/tendwright-icon.webp");
const WAVES: &str = include_str!("../assets/waves.svg");
const FONT: &[u8] = include_bytes!("../assets/inter.woff2");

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
        .route("/theme.css", get(theme))
        .route("/theme", post(choose_theme))
        .route("/icon.webp", asset("image/webp", ICON))
        .route("/waves.svg", asset("image/svg+xml", WAVES.as_bytes()))
        .route("/inter.woff2", asset("font/woff2", FONT))
}

/// Where people see GitHub. A test puts its own GitHub in place of both this and the API.
pub fn github_web_base() -> &'static str {
    match github_api_base() {
        "https://api.github.com" => "https://github.com",
        test => test,
    }
}

const LIGHT: &str = include_str!("../assets/light.css");

/// The colors that this visitor chose. Dark is what `site.css` has by itself. The choice is in a
/// file of its own so that no page has to know it.
async fn theme(headers: HeaderMap) -> impl IntoResponse {
    let light = headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .any(|part| part.trim() == "theme=light");
    let headers = [
        (CONTENT_TYPE, "text/css; charset=utf-8"),
        (CACHE_CONTROL, "private, no-store"),
    ];
    (headers, if light { LIGHT } else { "" })
}

#[derive(Deserialize)]
struct Choice {
    to: Theme,
    back: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    Light,
    Dark,
}

async fn choose_theme(Form(choice): Form<Choice>) -> impl IntoResponse {
    let to = match choice.to {
        Theme::Light => "light",
        Theme::Dark => "dark",
    };
    // Only to a page of this site, whatever the form says.
    let back = PAGES
        .iter()
        .find_map(|(path, _)| (*path == choice.back).then_some(*path))
        .unwrap_or("/");
    let cookie = format!("theme={to}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Lax");
    ([(SET_COOKIE, cookie)], Redirect::to(back))
}

const PAGES: [(&str, &str); 5] = [
    ("/", "Overview"),
    ("/activity", "Activity"),
    ("/statistics", "Statistics"),
    ("/milestones", "Milestones"),
    ("/opt-out", "Opt out"),
];

/// A page with its title on top. `here` is its place in the menu.
///
/// `body` is HTML: put anything from outside through [`escape`] first. So is `lead`, which may
/// be empty.
pub fn page(status: StatusCode, here: &str, title: &str, lead: &str, body: &str) -> Response {
    let lead = if lead.is_empty() {
        String::new()
    } else {
        format!("<p>{lead}</p>")
    };
    let top = format!(
        "<div class=\"top\"><p class=\"label\">{}Tendwright / public registry</p><h1>{}</h1>{lead}</div>",
        icon("cell"),
        escape(title)
    );
    whole_page(status, here, title, &format!("{top}\n{body}"))
}

/// The same around a `body` that brings its own heading.
pub fn whole_page(status: StatusCode, here: &str, title: &str, body: &str) -> Response {
    let title = escape(title);
    let menu: String = PAGES
        .iter()
        .map(|(path, name)| {
            let current = if *path == here {
                " aria-current=\"page\""
            } else {
                ""
            };
            format!("<a href=\"{path}\"{current}>{name}</a>")
        })
        .collect();
    let (sun, moon) = (icon("sun"), icon("moon"));
    let html = format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} · Tendwright registry</title>
<link rel="icon" type="image/webp" href="/icon.webp">
<link rel="preload" href="/inter.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/site.css">
<link rel="stylesheet" href="/theme.css">
</head>
<body>
<header><div>
<a class="brand" href="/"><img src="/icon.webp" alt="" width="50" height="47">Tend<span>wright</span></a>
<nav aria-label="Site">{menu}</nav>
<form class="theme" method="post" action="/theme"><input type="hidden" name="back" value="{here}">
<button name="to" value="light">{sun}Light</button><button name="to" value="dark">{moon}Dark</button></form>
</div></header>
<main>
{body}
</main>
<footer><span>Run by PatchHive, which makes Tendwright.</span> <a href="https://github.com/patchhive/tendwright">Source code</a></footer>
</body>
</html>
"##
    );
    // `form-action` also covers where a form's answer sends the browser, which is GitHub.
    let policy = format!(
        "default-src 'none'; style-src 'self'; img-src 'self'; font-src 'self'; form-action 'self' {}; \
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

/// A small drawing beside words that say the same.
pub fn icon(name: &str) -> String {
    let lines = match name {
        "merged" => {
            r#"<circle cx="6" cy="5" r="2.2"/><circle cx="6" cy="19" r="2.2"/><circle cx="18" cy="14" r="2.2"/><path d="M6 7.2v9.6M6 7.5c.5 4 4 6.5 9.8 6.5"/>"#
        }
        "closed" => {
            r#"<circle cx="6" cy="5" r="2.2"/><circle cx="6" cy="19" r="2.2"/><path d="M6 7.2v9.6M15 4l6 6M21 4l-6 6M18 14v7"/>"#
        }
        "draft" => {
            r#"<circle cx="6" cy="5" r="2.2"/><circle cx="6" cy="19" r="2.2"/><path d="M6 7.2v9.6M18 5v1M18 11v1M18 17v1"/>"#
        }
        "sun" => {
            r#"<circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/>"#
        }
        "moon" => r#"<path d="M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5z"/>"#,
        "open" => {
            r#"<circle cx="6" cy="5" r="2.2"/><circle cx="6" cy="19" r="2.2"/><circle cx="18" cy="19" r="2.2"/><path d="M6 7.2v9.6M18 16.8V9a4 4 0 0 0-4-4h-3M13.5 2.5L11 5l2.5 2.5"/>"#
        }
        _ => r#"<path d="M12 2.5l8.3 4.75v9.5L12 21.5l-8.3-4.75v-9.5z"/>"#,
    };
    format!("<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\">{lines}</svg>")
}
