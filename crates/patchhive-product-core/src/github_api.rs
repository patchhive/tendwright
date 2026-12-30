//! Where GitHub's API is. Release tests can point a finished program at a stand-in.

use std::sync::OnceLock;

use anyhow::{bail, Context, Result};

pub const TEST_GITHUB_API_URL: &str = "PATCHHIVE_TEST_GITHUB_API_URL";
const GITHUB_API: &str = "https://api.github.com";

/// GitHub's address, without a trailing slash.
pub fn github_api_base() -> &'static str {
    static BASE: OnceLock<String> = OnceLock::new();
    BASE.get_or_init(|| match test_address() {
        Ok(Some(address)) => address,
        // `check_github_api_setting` reports a bad value. Never send a token to it.
        Ok(None) | Err(_) => GITHUB_API.into(),
    })
}

/// Call once at startup, so that a bad value stops the program.
pub fn check_github_api_setting() -> Result<()> {
    if let Some(address) = test_address()? {
        tracing::warn!("{TEST_GITHUB_API_URL} is set: using {address} instead of GitHub");
    }
    Ok(())
}

fn test_address() -> Result<Option<String>> {
    match std::env::var(TEST_GITHUB_API_URL) {
        Ok(value) if !value.trim().is_empty() => parse_test_address(&value).map(Some),
        _ => Ok(None),
    }
}

/// Requests to this address carry the GitHub token. Names under `.test` are reserved and
/// never exist on the public internet, so a mistake cannot send the token to a stranger.
fn parse_test_address(value: &str) -> Result<String> {
    let url = reqwest::Url::parse(value.trim())
        .with_context(|| format!("{TEST_GITHUB_API_URL} is not an address"))?;
    let reserved = url.host_str().is_some_and(|host| host.ends_with(".test"));
    if !matches!(url.scheme(), "http" | "https") || !reserved || url.path() != "/" {
        bail!("{TEST_GITHUB_API_URL} is only for tests and must look like http://github.test");
    }
    Ok(url.origin().ascii_serialization())
}

#[cfg(test)]
mod tests {
    use super::parse_test_address;

    #[test]
    fn only_reserved_test_names_can_replace_github() {
        for (value, expected) in [
            ("http://github.test", "http://github.test"),
            (
                " http://api.github.test:8080/ ",
                "http://api.github.test:8080",
            ),
        ] {
            assert_eq!(parse_test_address(value).unwrap(), expected);
        }
        for value in [
            "https://api.github.com",
            "https://example.com",
            "http://github.test.example.com",
            "http://github.test@example.com",
            "http://example.com/github.test",
            "http://nottest",
            "http://127.0.0.1:9",
            "ftp://github.test",
            "github.test",
        ] {
            assert!(parse_test_address(value).is_err(), "{value} was accepted");
        }
    }
}
