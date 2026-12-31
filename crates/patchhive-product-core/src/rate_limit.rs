use axum::{
    extract::{ConnectInfo, Request},
    http::{
        header::{AUTHORIZATION, RETRY_AFTER},
        HeaderMap, HeaderValue, Method, StatusCode,
    },
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, SocketAddr},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const DEFAULT_WINDOW_SECS: u64 = 60;
const DEFAULT_STANDARD_MAX: usize = 300;
const DEFAULT_SENSITIVE_MAX: usize = 30;

#[derive(Debug, Clone, Copy)]
struct RateLimitConfig {
    window: Duration,
    standard_max: usize,
    sensitive_max: usize,
}

impl RateLimitConfig {
    fn from_env() -> Self {
        Self {
            window: Duration::from_secs(env_u64(
                "PATCHHIVE_RATE_LIMIT_WINDOW_SECS",
                DEFAULT_WINDOW_SECS,
            )),
            standard_max: env_usize("PATCHHIVE_RATE_LIMIT_MAX", DEFAULT_STANDARD_MAX),
            sensitive_max: env_usize("PATCHHIVE_RATE_LIMIT_SENSITIVE_MAX", DEFAULT_SENSITIVE_MAX),
        }
    }

    fn max_for(self, sensitive: bool) -> usize {
        if sensitive {
            self.sensitive_max
        } else {
            self.standard_max
        }
    }
}

struct RateLimiter {
    config: RateLimitConfig,
    buckets: Mutex<HashMap<String, VecDeque<Instant>>>,
    /// Operator keys that passed authentication, by hash, and when they last did.
    verified: Mutex<HashMap<String, Instant>>,
}

impl RateLimiter {
    fn from_env() -> Self {
        Self::new(RateLimitConfig::from_env())
    }

    fn new(config: RateLimitConfig) -> Self {
        Self {
            config,
            buckets: Mutex::new(HashMap::new()),
            verified: Mutex::new(HashMap::new()),
        }
    }

    fn remember_verified(&self, key_hash: String) {
        if let Ok(mut verified) = self.verified.lock() {
            let now = Instant::now();
            verified.retain(|_, seen| now.duration_since(*seen) < self.config.window);
            verified.insert(key_hash, now);
        }
    }

    fn recently_verified(&self, key_hash: &str) -> bool {
        self.verified.lock().is_ok_and(|verified| {
            verified
                .get(key_hash)
                .is_some_and(|seen| seen.elapsed() < self.config.window)
        })
    }

    fn check(&self, key: String, sensitive: bool) -> Result<(), u64> {
        let limit = self.config.max_for(sensitive);
        let now = Instant::now();
        let window = self.config.window;

        let Ok(mut buckets) = self.buckets.lock() else {
            tracing::error!("rate limiter lock poisoned; rejecting request");
            return Err(self.config.window.as_secs().max(1));
        };

        if buckets.len() >= 100 && buckets.len() % 100 == 0 {
            buckets.retain(|_, requests| {
                while requests
                    .front()
                    .is_some_and(|seen| now.duration_since(*seen) >= self.config.window)
                {
                    requests.pop_front();
                }
                !requests.is_empty()
            });
        }
        let bucket = buckets.entry(key).or_default();
        while bucket
            .front()
            .is_some_and(|seen| now.duration_since(*seen) >= window)
        {
            bucket.pop_front();
        }

        if bucket.len() >= limit {
            let retry_after = bucket
                .front()
                .map(|seen| {
                    window
                        .saturating_sub(now.duration_since(*seen))
                        .as_secs()
                        .max(1)
                })
                .unwrap_or(DEFAULT_WINDOW_SECS);
            return Err(retry_after);
        }

        bucket.push_back(now);
        Ok(())
    }
}

fn limiter() -> &'static RateLimiter {
    static LIMITER: OnceLock<RateLimiter> = OnceLock::new();
    LIMITER.get_or_init(RateLimiter::from_env)
}

pub async fn rate_limit_middleware(req: Request, next: Next) -> Response {
    limit(limiter(), req, next).await
}

async fn limit(limiter: &RateLimiter, req: Request, next: Next) -> Response {
    let peer_addr = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| *addr);
    let (method, path) = (req.method(), req.uri().path());
    if let Err(retry_after_seconds) = admit(limiter, method, path, req.headers(), peer_addr) {
        tracing::warn!(
            path,
            %method,
            retry_after_seconds,
            "PatchHive API rate limit exceeded"
        );
        return rate_limited_response(retry_after_seconds);
    }

    let key_hash = credential(req.headers()).map(|value| hash_identity(&value));
    let response = next.run(req).await;
    let verified = response
        .extensions()
        .get::<crate::auth::OperatorKeyVerified>();
    if let (Some(_), Some(key_hash)) = (verified, key_hash) {
        limiter.remember_verified(key_hash);
    }
    response
}

fn admit(
    limiter: &RateLimiter,
    method: &Method,
    path: &str,
    headers: &HeaderMap,
    peer_addr: Option<SocketAddr>,
) -> Result<(), u64> {
    // Engines mounted in one process all call from loopback. Counting them against
    // the operator's bucket let HiveCore's own polling starve operators and webhooks.
    if crate::auth::is_in_process_service_request(headers) {
        return Ok(());
    }
    // Signed deliveries often share one tunnel address with the operator.
    let webhook = path.starts_with("/webhook");
    let sensitive = is_sensitive_request(method, path);
    let bucket = match (webhook, sensitive) {
        (true, _) => "webhook",
        (false, true) => "sensitive",
        (false, false) => "standard",
    };
    let identity = request_identity(limiter, headers, peer_addr, sensitive);
    limiter.check(format!("{identity}:{bucket}"), sensitive && !webhook)
}

fn rate_limited_response(retry_after_seconds: u64) -> Response {
    let mut response = (
        StatusCode::TOO_MANY_REQUESTS,
        Json(json!({
            "error": "rate_limited",
            "message": "Too many requests. Try again after the retry window.",
            "retry_after_seconds": retry_after_seconds,
        })),
    )
        .into_response();

    let retry_after = HeaderValue::from_str(&retry_after_seconds.to_string())
        .unwrap_or_else(|_| HeaderValue::from_static("60"));
    response.headers_mut().insert(RETRY_AFTER, retry_after);
    response
}

fn is_sensitive_request(method: &Method, path: &str) -> bool {
    (path.starts_with("/auth/") && path != "/auth/status")
        || matches!(
            method,
            &Method::POST | &Method::PUT | &Method::PATCH | &Method::DELETE
        )
}

fn request_identity(
    limiter: &RateLimiter,
    headers: &HeaderMap,
    peer_addr: Option<SocketAddr>,
    sensitive: bool,
) -> String {
    let client = client_ip(headers, peer_addr, trust_proxy_enabled());
    if sensitive {
        return client
            .map(|ip| format!("sensitive-peer:{}", hash_identity(&ip)))
            .unwrap_or_else(|| "sensitive-unknown-peer".to_string());
    }
    // Only a key that has passed authentication gets its own allowance. Otherwise a
    // caller could start a fresh one by making up another key.
    credential(headers)
        .map(|token| hash_identity(&token))
        .filter(|key_hash| limiter.recently_verified(key_hash))
        .map(|key_hash| format!("api:{key_hash}"))
        .or_else(|| client.map(|ip| format!("anon:{}", hash_identity(&ip))))
        .unwrap_or_else(|| "anonymous".to_string())
}

fn trust_proxy_enabled() -> bool {
    matches!(
        std::env::var("PATCHHIVE_TRUST_PROXY").ok().as_deref(),
        Some("1" | "true" | "TRUE" | "yes" | "on")
    )
}

/// Resolve anonymous identity from the real socket peer. Forwarded identity is
/// considered only when the deployment explicitly opts into proxy trust.
fn client_ip(
    headers: &HeaderMap,
    peer_addr: Option<SocketAddr>,
    trust_proxy: bool,
) -> Option<String> {
    if trust_proxy {
        // Proxies append, so the client is the last entry that is not a proxy on this
        // host. Anything before it may have been written by the client itself.
        let seen: Vec<IpAddr> = crate::auth::forwarded_chain(headers)
            .filter_map(|entry| entry.parse().ok())
            .collect();
        if let Some(ip) = seen.iter().rfind(|ip| !ip.is_loopback()).or(seen.last()) {
            return Some(ip.to_string());
        }
    }
    peer_addr.map(|addr| addr.ip().to_string())
}

/// A key in a header, or the session of one of Tendwright's pages.
fn credential(headers: &HeaderMap) -> Option<String> {
    header_token(headers)
        .or_else(|| crate::suite_sign_in::request_session(headers).map(str::to_string))
}

fn header_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-api-key")
        .or_else(|| headers.get(AUTHORIZATION))
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim_start_matches("Bearer ").trim().to_string())
        .filter(|value| !value.is_empty())
}

fn hash_identity(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hex::encode(hasher.finalize())
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(default)
}

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_and_mutating_requests_are_sensitive() {
        assert!(is_sensitive_request(&Method::POST, "/auth/login"));
        assert!(!is_sensitive_request(&Method::GET, "/auth/status"));
        assert!(is_sensitive_request(&Method::POST, "/scan"));
        assert!(is_sensitive_request(&Method::DELETE, "/rules/example"));
        assert!(!is_sensitive_request(&Method::GET, "/health"));
        assert!(!is_sensitive_request(&Method::GET, "/runs"));
    }

    #[test]
    fn limiter_blocks_after_window_capacity() {
        let limiter = RateLimiter::new(RateLimitConfig {
            window: Duration::from_secs(60),
            standard_max: 2,
            sensitive_max: 1,
        });

        assert!(limiter.check("anonymous:standard".into(), false).is_ok());
        assert!(limiter.check("anonymous:standard".into(), false).is_ok());
        assert!(limiter.check("anonymous:standard".into(), false).is_err());

        assert!(limiter.check("anonymous:sensitive".into(), true).is_ok());
        let retry_after = limiter
            .check("anonymous:sensitive".into(), true)
            .expect_err("sensitive bucket should be full");
        assert!(retry_after >= 1);
    }

    fn test_limiter(standard_max: usize, sensitive_max: usize) -> RateLimiter {
        RateLimiter::new(RateLimitConfig {
            window: Duration::from_secs(60),
            standard_max,
            sensitive_max,
        })
    }

    #[test]
    fn a_verified_key_has_its_own_hashed_identity() {
        let limiter = test_limiter(1, 1);
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_static("secret-key"));
        let peer = Some("127.0.0.1:9000".parse().unwrap());

        assert!(request_identity(&limiter, &headers, peer, false).starts_with("anon:"));
        limiter.remember_verified(hash_identity("secret-key"));
        let identity = request_identity(&limiter, &headers, peer, false);
        assert!(identity.starts_with("api:"));
        assert!(!identity.contains("secret-key"));
    }

    /// Made-up keys share one allowance, and cannot use up a real operator's.
    #[tokio::test]
    async fn made_up_keys_share_the_callers_allowance() {
        use axum::{body::Body, middleware::from_fn, routing::get, Router};
        use tower::ServiceExt;

        const KEY_HASH: &str = "PATCHHIVE_TEST_MADE_UP_KEYS_HASH";
        std::env::set_var(KEY_HASH, hash_identity("real-key"));
        let config = crate::auth::ApiKeyAuthConfig::new(KEY_HASH, "t-");
        let config: &'static _ = Box::leak(Box::new(config));
        let limiter: &'static _ = Box::leak(Box::new(test_limiter(3, 3)));
        let app = Router::new()
            .route("/runs", get(|| async { "ok" }))
            .layer(from_fn(move |req: Request, next: Next| {
                crate::auth::auth_middleware(config, req.headers().clone(), req, next)
            }))
            .layer(from_fn(move |req: Request, next: Next| {
                limit(limiter, req, next)
            }));
        let status = |key: String| {
            let request = Request::builder()
                .uri("/runs")
                .header("x-api-key", key)
                .body(Body::empty())
                .unwrap();
            let app = app.clone();
            async move { app.oneshot(request).await.unwrap().status().as_u16() }
        };

        assert_eq!(status("real-key".into()).await, 200);
        for expected in [401, 401, 429, 429] {
            assert_eq!(status(uuid::Uuid::new_v4().to_string()).await, expected);
        }
        assert_eq!(status("real-key".into()).await, 200);
    }

    #[test]
    fn anonymous_identity_uses_the_socket_peer() {
        let headers = HeaderMap::new();
        let limiter = test_limiter(1, 1);
        let first = request_identity(
            &limiter,
            &headers,
            Some("192.0.2.10:4000".parse().unwrap()),
            false,
        );
        let second = request_identity(
            &limiter,
            &headers,
            Some("192.0.2.11:4000".parse().unwrap()),
            false,
        );

        assert!(first.starts_with("anon:"));
        assert_ne!(first, second);
    }

    #[test]
    fn forwarded_identity_is_ignored_without_proxy_opt_in() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("198.51.100.8"));
        let peer: SocketAddr = "192.0.2.10:4000".parse().unwrap();

        assert_eq!(
            client_ip(&headers, Some(peer), false).as_deref(),
            Some("192.0.2.10")
        );
        assert_eq!(
            client_ip(&headers, Some(peer), true).as_deref(),
            Some("198.51.100.8")
        );
    }

    #[test]
    fn a_client_cannot_choose_its_own_forwarded_identity() {
        let peer: SocketAddr = "192.0.2.10:4000".parse().unwrap();
        let seen = |value: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert("x-forwarded-for", HeaderValue::from_static(value));
            client_ip(&headers, Some(peer), true).unwrap()
        };
        assert_eq!(seen("10.9.9.9, 198.51.100.8"), "198.51.100.8");
        assert_eq!(seen("10.9.9.9, 198.51.100.8, 127.0.0.1"), "198.51.100.8");
        assert_eq!(seen("127.0.0.1"), "127.0.0.1");
    }

    /// HiveCore polls every product from loopback. That must not spend the allowance
    /// operators have, and operators must not spend the one signed deliveries have.
    #[test]
    fn engine_calls_operators_and_webhooks_do_not_share_an_allowance() {
        let config = crate::auth::ApiKeyAuthConfig::new("PATCHHIVE_TEST_LIMIT_KEY", "t-")
            .with_service_token("PATCHHIVE_TEST_LIMIT_SERVICE", "t-svc-");
        let token = crate::auth::configure_in_process_service_token(&config).unwrap();
        let mut engine = HeaderMap::new();
        engine.insert(
            crate::auth::SERVICE_TOKEN_HEADER,
            HeaderValue::from_str(&token).unwrap(),
        );
        let limiter = RateLimiter::new(RateLimitConfig {
            window: Duration::from_secs(60),
            standard_max: 2,
            sensitive_max: 1,
        });
        let post = |path: &str, headers: &HeaderMap| {
            let peer = Some("127.0.0.1:9000".parse().unwrap());
            admit(&limiter, &Method::POST, path, headers, peer)
        };
        let operator = HeaderMap::new();
        for _ in 0..5 {
            assert!(post("/run", &engine).is_ok());
        }
        assert!(post("/run", &operator).is_ok());
        assert!(post("/run", &operator).is_err());
        assert!(post("/webhook/github", &operator).is_ok());
    }
}
