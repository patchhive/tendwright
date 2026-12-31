//! The AI keys in RepoReaper's settings, and the one address each may be sent to.

use anyhow::{bail, Result};

use crate::{agents::OPENROUTER_BASE_URL, ai_local, state::AgentConfig};

fn clean_env(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// The key saved for a provider with a fixed address. Others need [`saved_key_for`].
pub fn saved_key(provider: &str) -> Option<String> {
    let provider_specific = match provider {
        "openai" => clean_env("OPENAI_API_KEY"),
        "anthropic" => clean_env("ANTHROPIC_API_KEY"),
        "gemini" => clean_env("GEMINI_API_KEY").or_else(|| clean_env("GOOGLE_API_KEY")),
        "groq" => clean_env("GROQ_API_KEY"),
        "openrouter" => clean_env("OPENROUTER_API_KEY"),
        "custom" => clean_env("CUSTOM_AI_API_KEY").or_else(|| clean_env("OPENAI_API_KEY")),
        _ => None,
    };

    provider_specific.or_else(|| clean_env("PROVIDER_API_KEY"))
}

fn base_url_setting(provider: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match provider {
        "openai" => ("OPENAI_BASE_URL", Some("https://api.openai.com/v1")),
        "groq" => ("GROQ_BASE_URL", Some("https://api.groq.com/openai/v1")),
        "openrouter" => ("OPENROUTER_BASE_URL", Some(OPENROUTER_BASE_URL)),
        "custom" => ("CUSTOM_AI_BASE_URL", None),
        _ => return None,
    })
}

/// The address in the settings, or the provider's own.
pub fn configured_base_url(provider: &str) -> Option<String> {
    let (setting, default) = base_url_setting(provider)?;
    clean_env(setting).or_else(|| default.map(str::to_string))
}

/// The saved key, if `base` is the address it was saved for.
///
/// A request or an agent may name any address. Sending the saved key there would hand
/// it to whoever runs that address.
pub fn saved_key_for(provider: &str, base: &str) -> Result<Option<String>> {
    // The local gateway has a credential of its own.
    if ai_local::is_configured_gateway_base(base) {
        return Ok(None);
    }
    let Some(key) = saved_key(provider) else {
        return Ok(None);
    };
    let Some((setting, default)) = base_url_setting(provider) else {
        bail!("Provider {provider} has no address for its saved key");
    };
    let allowed = clean_env(setting)
        .into_iter()
        .chain(default.map(Into::into));
    if allowed
        .into_iter()
        .any(|allowed| same_address(&allowed, base))
    {
        return Ok(Some(key));
    }
    bail!("The saved API key is not sent to {base}. Enter an API key for this address, or set {setting} to it")
}

/// Carry an agent's key over when a save leaves it blank, unless it would then go
/// to a different provider or address.
pub fn keep_agent_key(agent: &mut AgentConfig, prior: Option<&AgentConfig>) {
    let Some(prior) = prior.filter(|_| agent.api_key.is_none()) else {
        return;
    };
    let address = |agent: &AgentConfig| {
        agent
            .base_url
            .clone()
            .or_else(|| configured_base_url(&agent.provider))
            .unwrap_or_default()
    };
    if prior.provider == agent.provider && same_address(&address(prior), &address(agent)) {
        agent.api_key = prior.api_key.clone();
    }
}

fn same_address(left: &str, right: &str) -> bool {
    let normal = |value: &str| {
        let value = value.trim().trim_end_matches('/');
        reqwest::Url::parse(value).map_or_else(|_| value.to_string(), String::from)
    };
    normal(left) == normal(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_key_only_goes_to_its_own_address() {
        // No other test reads these two settings.
        std::env::set_var("GROQ_API_KEY", "saved-groq-key");
        std::env::set_var("GROQ_BASE_URL", "https://groq.internal.example/v1/");

        for own in [
            "https://GROQ.internal.example/v1",
            "https://api.groq.com/openai/v1/",
        ] {
            let key = saved_key_for("groq", own).unwrap();
            assert_eq!(key.as_deref(), Some("saved-groq-key"), "{own}");
        }
        for other in [
            "https://elsewhere.example/v1",
            "https://groq.internal.example:8443/v1",
            "http://groq.internal.example/v1",
            "https://groq.internal.example.elsewhere.example/v1",
            "https://groq.internal.example@elsewhere.example/v1",
        ] {
            let error = saved_key_for("groq", other).unwrap_err().to_string();
            assert!(error.contains("GROQ_BASE_URL"), "{error}");
            assert!(!error.contains("saved-groq-key"));
        }
    }

    #[test]
    fn an_agents_key_does_not_follow_a_changed_address() {
        let agent = |provider: &str, base_url: Option<&str>, api_key: Option<&str>| {
            serde_json::from_value::<AgentConfig>(serde_json::json!({
                "id": "a", "name": "A", "role": "smith", "model": "m",
                "provider": provider, "base_url": base_url, "api_key": api_key,
            }))
            .unwrap()
        };
        let prior = agent(
            "custom",
            Some("https://agent-ai.example/v1"),
            Some("agent-key"),
        );
        let saved = |provider, base_url, api_key| {
            let mut next = agent(provider, base_url, api_key);
            keep_agent_key(&mut next, Some(&prior));
            next.api_key
        };

        let same = saved("custom", Some("https://agent-ai.example/v1/"), None);
        assert_eq!(same.as_deref(), Some("agent-key"));
        assert_eq!(
            saved("custom", Some("https://other.example/v1"), None),
            None
        );
        assert_eq!(saved("custom", None, None), None);
        assert_eq!(saved("anthropic", None, None), None);
        let typed = saved("custom", Some("https://other.example/v1"), Some("new"));
        assert_eq!(typed.as_deref(), Some("new"));
    }
}
