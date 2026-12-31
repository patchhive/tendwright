//! Where a repository's administrator opts it out by signing in with GitHub.
//!
//! One sign-in does one thing. What to do waits in a cookie while the visitor is at GitHub, so
//! nothing about them is kept here, and GitHub's token is used once and given back.

use std::sync::Arc;

use anyhow::{Context, Result};
use axum::{
    extract::{Form, Query, State},
    http::{
        header::{COOKIE, LOCATION, ORIGIN, SET_COOKIE},
        HeaderMap, StatusCode,
    },
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use patchhive_product_core::{
    auth::constant_time_secret_eq, github_api::github_api_base, scope_policy::normalize_repo_name,
};
use reqwest::Url;
use serde::Deserialize;

use crate::{
    config::SignIn,
    routes::{opt_out, withdraw},
    site::{escape, github_web_base, page},
    state::AppState,
};

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/opt-out", get(form))
        .route("/opt-out/start", post(start))
        .route("/opt-out/callback", get(callback))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Action {
    OptOut,
    Withdraw,
}

impl Action {
    fn as_str(self) -> &'static str {
        match self {
            Self::OptOut => "opt-out",
            Self::Withdraw => "withdraw",
        }
    }
}

#[derive(Deserialize)]
struct Wish {
    repository: String,
    action: Action,
}

#[derive(Deserialize)]
struct FromGitHub {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

const LEAD: &str = "Do you administer a repository on GitHub, and want PatchHive's tools to stay out of it? Name it here. You don't have to say why.";
const FORM: &str = r#"<form method="post" action="/opt-out/start" class="panel">
<label for="repository">Repository</label>
<input id="repository" name="repository" required maxlength="200" placeholder="owner/repository" autocapitalize="none" autocomplete="off" spellcheck="false">
<div class="row">
<button name="action" value="opt-out" class="button primary">Opt out with GitHub</button>
<button name="action" value="withdraw" class="button">Withdraw an opt-out</button>
</div>
<p class="note">The sign-in asks for no access to your code.</p>
</form>"#;
const NO_FORM: &str = r#"<p class="panel">Signing in with GitHub isn't set up on this registry yet, so this page can't take opt-outs.</p>"#;
const ABOUT: &str = r#"<section class="panel"><h2>What it changes</h2>
<ul>
<li>Tendwright installs read this list at least once an hour. After that they no longer look for work in your repository, and write nothing there.</li>
<li>An operator can switch the list off. That install then writes only to repositories that its own GitHub account administers.</li>
<li>A pull request that is already open stays open until you close it.</li>
<li>Tendwright is open source, so a changed copy could ignore this list. GitHub lets you block any account that bothers you.</li>
</ul></section>
<section class="panel"><h2>What is kept</h2>
<p>The <a href="/v1/public/repository-opt-outs">public list</a> has the repository's name, whether it is opted out, and when that changed. Your GitHub name is stored as the record of who asked, and is not published. The sign-in is given up as soon as GitHub has confirmed that you administer the repository.</p>
<p>A private repository can't go on a public list. To keep Tendwright out of one, remove its access on GitHub.</p></section>"#;

async fn form(State(state): State<Arc<AppState>>) -> Response {
    let form = if state.sign_in.is_some() {
        FORM
    } else {
        NO_FORM
    };
    page(
        StatusCode::OK,
        "/opt-out",
        "Keep Tendwright out of your repository",
        LEAD,
        &format!("{form}\n<div class=\"pair\">{ABOUT}</div>"),
    )
}

/// Checks the wish, then sends the visitor to GitHub with it.
async fn start(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Form(wish): Form<Wish>,
) -> Response {
    let Some(sign_in) = &state.sign_in else {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "Signing in isn't set up on this registry yet.",
        );
    };
    // Otherwise another site could have its visitors opt out their repositories unasked.
    let origin = headers.get(ORIGIN).and_then(|value| value.to_str().ok());
    if origin != Some(&sign_in.public_url.origin().ascii_serialization()) {
        return problem(
            StatusCode::FORBIDDEN,
            "This has to be sent from the registry's own page.",
        );
    }
    let Some(repository) = repository_name(&wish.repository) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Write the repository as owner/repository.",
        );
    };
    let secret = uuid::Uuid::new_v4().simple().to_string();
    let location = match Url::parse_with_params(
        &format!("{}/login/oauth/authorize", github_web_base()),
        [
            ("client_id", sign_in.client_id.as_str()),
            ("redirect_uri", &callback_url(sign_in)),
            ("state", &secret),
            ("allow_signup", "false"),
        ],
    ) {
        Ok(url) => url.to_string(),
        Err(error) => return broken(&error.into()),
    };
    let waiting = format!("{secret}.{}.{repository}", wish.action.as_str());
    let headers = [
        (LOCATION, location),
        (SET_COOKIE, cookie(sign_in, &waiting, 600)),
    ];
    (StatusCode::SEE_OTHER, headers).into_response()
}

/// GitHub sends the visitor back here.
async fn callback(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(answer): Query<FromGitHub>,
) -> Response {
    let Some(sign_in) = &state.sign_in else {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "Signing in isn't set up on this registry yet.",
        );
    };
    let mut response = finish(&state, sign_in, &headers, answer).await;
    // Whatever came of it, this sign-in is over.
    if let Ok(over) = cookie(sign_in, "", 0).parse() {
        response.headers_mut().insert(SET_COOKIE, over);
    }
    response
}

async fn finish(
    state: &AppState,
    sign_in: &SignIn,
    headers: &HeaderMap,
    answer: FromGitHub,
) -> Response {
    let presented = answer.state.unwrap_or_default();
    let Some((action, repository)) = waiting_wish(sign_in, headers, &presented) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "This sign-in is already over, or it began in another browser. If the page said before that it worked, it did.",
        );
    };
    let code = match (answer.code, answer.error) {
        (Some(code), None) => code,
        _ => {
            return problem(
                StatusCode::BAD_REQUEST,
                "GitHub did not sign you in. Nothing was changed.",
            )
        }
    };
    let token = match exchange(state, sign_in, &code).await {
        Ok(token) => token,
        Err(error) => return broken(&error),
    };
    let done = match action {
        Action::OptOut => opt_out(state, &token, &repository, "").await,
        Action::Withdraw => withdraw(state, &token, &repository).await,
    };
    if let Err(error) = give_back(state, sign_in, &token).await {
        tracing::warn!("a used GitHub sign-in could not be ended: {error:#}");
    }
    let entry = match done {
        Ok(entry) => entry,
        Err((status, error)) => {
            return problem(
                status,
                &format!(
                    "{} Nothing was changed for {repository}.",
                    error.0.message.trim_end()
                ),
            )
        }
    };
    let name = escape(&entry.repository);
    let (title, text) = match action {
        Action::OptOut => (
            "You're opted out",
            format!("<b>{name}</b> is on the list. Tendwright installs read the list at least once an hour."),
        ),
        Action::Withdraw => (
            "Opt-out withdrawn",
            format!("<b>{name}</b> is no longer opted out. You can opt out again at any time."),
        ),
    };
    page(
        StatusCode::OK,
        "/opt-out",
        title,
        "",
        &format!("<div class=\"panel good\"><p>{text}</p><p><a href=\"/opt-out\">Do another one</a></p></div>"),
    )
}

/// `owner/repository`, also when someone pastes the address of its page.
fn repository_name(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let name = ["https://github.com/", "http://github.com/", "github.com/"]
        .iter()
        .find_map(|start| typed.strip_prefix(start))
        .unwrap_or(typed)
        .trim_end_matches('/');
    normalize_repo_name(name.strip_suffix(".git").unwrap_or(name))
}

fn callback_url(sign_in: &SignIn) -> String {
    format!("{}opt-out/callback", sign_in.public_url)
}

/// Browsers accept a name that starts with `__Host-` only from this exact host over HTTPS, so
/// another patchhive.dev site cannot plant one.
fn cookie_name(sign_in: &SignIn) -> &'static str {
    match sign_in.public_url.scheme() {
        "https" => "__Host-opt-out",
        _ => "opt-out",
    }
}

fn cookie(sign_in: &SignIn, value: &str, seconds: u32) -> String {
    let secure = match sign_in.public_url.scheme() {
        "https" => "; Secure",
        _ => "",
    };
    format!(
        "{}={value}; Path=/; Max-Age={seconds}; HttpOnly; SameSite=Lax{secure}",
        cookie_name(sign_in)
    )
}

/// What this browser asked for, if GitHub's answer belongs to it.
fn waiting_wish(
    sign_in: &SignIn,
    headers: &HeaderMap,
    presented: &str,
) -> Option<(Action, String)> {
    let start = format!("{}=", cookie_name(sign_in));
    let waiting = headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|part| part.trim().strip_prefix(&start))?;
    let mut parts = waiting.splitn(3, '.');
    let secret = parts.next()?;
    if secret.is_empty() || !constant_time_secret_eq(presented, secret) {
        return None;
    }
    let action = match parts.next()? {
        "opt-out" => Action::OptOut,
        "withdraw" => Action::Withdraw,
        _ => return None,
    };
    Some((action, normalize_repo_name(parts.next()?)?))
}

/// The visitor's own token, in exchange for the code that GitHub sent along with them.
async fn exchange(state: &AppState, sign_in: &SignIn, code: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct Answer {
        access_token: Option<String>,
        error: Option<String>,
    }
    let answer: Answer = state
        .http
        .post(format!("{}/login/oauth/access_token", github_web_base()))
        .header("Accept", "application/json")
        .header("User-Agent", "patchhive-opt-out-verifier/0.1")
        .json(&serde_json::json!({
            "client_id": sign_in.client_id,
            "client_secret": sign_in.client_secret,
            "code": code,
            "redirect_uri": callback_url(sign_in),
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    answer
        .access_token
        .filter(|token| !token.is_empty())
        .with_context(|| {
            let reason = answer.error.unwrap_or_else(|| "no reason".into());
            format!("GitHub gave no token: {reason}")
        })
}

async fn give_back(state: &AppState, sign_in: &SignIn, token: &str) -> Result<()> {
    state
        .http
        .delete(format!(
            "{}/applications/{}/token",
            github_api_base(),
            sign_in.client_id
        ))
        .basic_auth(&sign_in.client_id, Some(&sign_in.client_secret))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "patchhive-opt-out-verifier/0.1")
        .json(&serde_json::json!({ "access_token": token }))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

fn problem(status: StatusCode, text: &str) -> Response {
    page(
        status,
        "/opt-out",
        "That didn't work",
        "",
        &format!(
            "<div class=\"panel bad\"><p>{}</p><p><a href=\"/opt-out\">Try again</a></p></div>",
            escape(text)
        ),
    )
}

fn broken(error: &anyhow::Error) -> Response {
    tracing::error!("a sign-in failed: {error:#}");
    problem(
        StatusCode::BAD_GATEWAY,
        "GitHub could not finish the sign-in. Nothing was changed. Please try again.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign_in(url: &str) -> SignIn {
        SignIn {
            client_id: "id".into(),
            client_secret: "secret".into(),
            public_url: Url::parse(url).unwrap(),
        }
    }

    #[test]
    fn a_repository_is_recognized_by_name_or_address() {
        for typed in [
            "Acme/Calc.js",
            " acme/calc.js/ ",
            "https://github.com/acme/calc.js",
            "github.com/acme/calc.js.git",
        ] {
            assert_eq!(repository_name(typed).as_deref(), Some("acme/calc.js"));
        }
        for typed in ["", "acme", "https://example.com/acme/calc", "acme/<b>"] {
            assert_eq!(repository_name(typed), None, "{typed}");
        }
    }

    #[test]
    fn an_answer_counts_only_in_the_browser_that_asked() {
        let site = sign_in("https://registry.example");
        let with = |cookie: &str| HeaderMap::from_iter([(COOKIE, cookie.parse().unwrap())]);
        let mine = with("other=1; __Host-opt-out=abc.withdraw.acme/calc.js");
        assert_eq!(
            waiting_wish(&site, &mine, "abc"),
            Some((Action::Withdraw, "acme/calc.js".into()))
        );
        assert_eq!(waiting_wish(&site, &mine, "abd"), None);
        assert_eq!(waiting_wish(&site, &mine, ""), None);
        assert_eq!(waiting_wish(&site, &HeaderMap::new(), "abc"), None);
        for planted in [
            "opt-out=abc.withdraw.acme/calc",
            "__Host-opt-out=.opt-out.acme/calc",
            "__Host-opt-out=abc.delete.acme/calc",
            "__Host-opt-out=abc.opt-out.acme",
        ] {
            assert_eq!(waiting_wish(&site, &with(planted), "abc"), None);
            assert_eq!(waiting_wish(&site, &with(planted), ""), None);
        }
    }

    #[test]
    fn the_cookie_needs_https_except_on_this_machine() {
        let public = cookie(&sign_in("https://registry.example"), "x", 600);
        assert!(public.starts_with("__Host-opt-out=x; Path=/;") && public.ends_with("; Secure"));
        assert!(!cookie(&sign_in("http://localhost:8130"), "x", 600).contains("Secure"));
    }
}
