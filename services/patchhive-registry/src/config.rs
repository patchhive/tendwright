use anyhow::{ensure, Context, Result};
use reqwest::Url;
use std::{net::SocketAddr, path::PathBuf};

pub struct Config {
    pub bind_addr: SocketAddr,
    pub db_path: PathBuf,
    pub registration: Registration,
    pub opt_out_sync_key: Option<String>,
    /// Without it, the opt-out page says that signing in is not possible yet.
    pub sign_in: Option<SignIn>,
    /// Without it, the site has no numbers to show.
    pub watched: Option<Watched>,
}

/// The GitHub account whose pull requests the site counts.
#[derive(Clone)]
pub struct Watched {
    pub account: String,
    /// Owners of our own repositories, in lowercase. Those are counted apart.
    pub own: Vec<String>,
    /// GitHub answers without one too, only less often.
    pub token: Option<String>,
}

/// Who may register an install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Registration {
    /// Only for a registry that nobody but this machine can reach.
    Open,
    WithKey(String),
    Closed,
}

/// The GitHub OAuth app that repository owners sign in with.
#[derive(Clone)]
pub struct SignIn {
    pub client_id: String,
    pub client_secret: String,
    /// Where visitors reach this registry, such as `https://tendwright.patchhive.dev`.
    pub public_url: Url,
}

const PUBLIC_URL: &str = "PATCHHIVE_REGISTRY_PUBLIC_URL";
const CLIENT_ID: &str = "PATCHHIVE_REGISTRY_GITHUB_CLIENT_ID";
const CLIENT_SECRET: &str = "PATCHHIVE_REGISTRY_GITHUB_CLIENT_SECRET";

fn setting(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let bind_addr = Self::bind_addr()?;
        let registration = match setting("PATCHHIVE_REGISTRY_REGISTRATION_KEY") {
            Some(key) => Registration::WithKey(key),
            None if bind_addr.ip().is_loopback() => Registration::Open,
            None => Registration::Closed,
        };
        Ok(Self {
            bind_addr,
            db_path: Self::db_path(),
            registration,
            opt_out_sync_key: setting("PATCHHIVE_REGISTRY_OPT_OUT_SYNC_KEY"),
            sign_in: sign_in(
                setting(PUBLIC_URL),
                setting(CLIENT_ID),
                setting(CLIENT_SECRET),
            )?,
            watched: setting("PATCHHIVE_REGISTRY_ACCOUNT").map(|account| Watched {
                own: setting("PATCHHIVE_REGISTRY_OWN_OWNERS")
                    .unwrap_or_default()
                    .split(',')
                    .chain([account.as_str()])
                    .map(|owner| owner.trim().to_lowercase())
                    .filter(|owner| !owner.is_empty())
                    .collect(),
                token: setting("PATCHHIVE_REGISTRY_GITHUB_TOKEN"),
                account,
            }),
        })
    }

    pub fn bind_addr() -> Result<SocketAddr> {
        setting("PATCHHIVE_REGISTRY_BIND_ADDR")
            .unwrap_or_else(|| "127.0.0.1:8130".to_string())
            .parse()
            .context("PATCHHIVE_REGISTRY_BIND_ADDR must be a socket address")
    }

    pub fn db_path() -> PathBuf {
        setting("PATCHHIVE_REGISTRY_DB_PATH")
            .unwrap_or_else(|| "patchhive-registry.db".to_string())
            .into()
    }
}

/// A half-made setup is an error, so that it is noticed before an owner tries to sign in.
fn sign_in(
    public_url: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
) -> Result<Option<SignIn>> {
    let (client_id, client_secret) = match (client_id, client_secret) {
        (None, None) => return Ok(None),
        (Some(id), Some(secret)) => (id, secret),
        _ => anyhow::bail!("Set both {CLIENT_ID} and {CLIENT_SECRET}, or neither"),
    };
    let public_url = public_url
        .with_context(|| format!("{PUBLIC_URL} is required for signing in with GitHub"))?;
    let public_url =
        Url::parse(&public_url).with_context(|| format!("{PUBLIC_URL} is not an address"))?;
    let private_host = public_url
        .host_str()
        .is_some_and(|host| matches!(host, "localhost" | "127.0.0.1") || host.ends_with(".test"));
    ensure!(
        public_url.scheme() == "https" || (public_url.scheme() == "http" && private_host),
        "{PUBLIC_URL} must start with https://"
    );
    ensure!(
        public_url.path() == "/" && public_url.query().is_none(),
        "{PUBLIC_URL} must have no path"
    );
    Ok(Some(SignIn {
        client_id,
        client_secret,
        public_url,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_made_sign_in_is_an_error() {
        let some = |value: &str| Some(value.to_string());
        assert!(sign_in(some("https://a.example"), None, None)
            .unwrap()
            .is_none());
        assert!(sign_in(some("https://a.example"), some("id"), some("s"))
            .unwrap()
            .is_some());
        for (url, id, secret) in [
            (some("https://a.example"), some("id"), None),
            (some("https://a.example"), None, some("s")),
            (None, some("id"), some("s")),
            (some("http://a.example"), some("id"), some("s")),
            (some("https://a.example/registry"), some("id"), some("s")),
        ] {
            assert!(sign_in(url.clone(), id, secret).is_err(), "{url:?}");
        }
    }
}
