//! One sign-in for all of Tendwright.
//!
//! Tendwright serves every product from one address, so its key opens every product, and
//! a browser that signed in once stays signed in on all of their pages. The browser holds
//! a session cookie that no script can read. The key itself is never stored there.
//!
//! A product that runs alone never calls [`enable`], and keeps its own key.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use axum::http::{header, HeaderMap};

/// Pages send this with every request. A cookie alone is not enough: another site, or
/// another program on the same computer, could make a browser send the cookie, but it
/// cannot add a header without permission that the server never gives.
pub const SESSION_HEADER: &str = "X-Tendwright-Session";
const COOKIE: &str = "tendwright_session";
const IDLE: Duration = Duration::from_secs(12 * 60 * 60);
const LONGEST: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MOST: usize = 200;

#[derive(Clone, Copy)]
struct Session {
    opened: Instant,
    used: Instant,
}

impl Session {
    fn is_over(&self, now: Instant) -> bool {
        now.duration_since(self.used) >= IDLE || now.duration_since(self.opened) >= LONGEST
    }
}

#[derive(Default)]
struct Sessions(HashMap<String, Session>);

impl Sessions {
    fn open(&mut self, now: Instant) -> String {
        self.0.retain(|_, session| !session.is_over(now));
        if self.0.len() >= MOST {
            let oldest = self.0.iter().min_by_key(|(_, session)| session.used);
            if let Some(oldest) = oldest.map(|(id, _)| id.clone()) {
                self.0.remove(&oldest);
            }
        }
        let secret = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()]
            .map(|part| part.simple().to_string())
            .concat();
        let session = Session {
            opened: now,
            used: now,
        };
        self.0.insert(crate::auth::hash_token(&secret), session);
        secret
    }

    fn renew(&mut self, secret: &str, now: Instant) -> bool {
        match self.0.get_mut(&crate::auth::hash_token(secret)) {
            Some(session) if !session.is_over(now) => {
                session.used = now;
                true
            }
            _ => false,
        }
    }

    fn close(&mut self, secret: &str) {
        self.0.remove(&crate::auth::hash_token(secret));
    }
}

static KEY_VARIABLE: OnceLock<&'static str> = OnceLock::new();

fn sessions() -> &'static Mutex<Sessions> {
    static SESSIONS: OnceLock<Mutex<Sessions>> = OnceLock::new();
    SESSIONS.get_or_init(Mutex::default)
}

/// Let the key whose hash is in `key_variable` open every product in this process.
pub fn enable(key_variable: &'static str) {
    KEY_VARIABLE.get_or_init(|| key_variable);
}

/// The hash of Tendwright's key, if this process is Tendwright and has one.
pub(crate) fn key_hash() -> Option<String> {
    let hash = crate::auth::stored_env_value(KEY_VARIABLE.get()?);
    (!hash.is_empty()).then_some(hash)
}

/// Cookies ignore the port, so two installs on one computer would sign each other out.
fn cookie_name(headers: &HeaderMap) -> String {
    let port = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .and_then(|host| host.rsplit_once(':'))
        .map(|(_, port)| port)
        .filter(|port| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()));
    match port {
        Some(port) => format!("{COOKIE}_{port}"),
        None => COOKIE.into(),
    }
}

/// The session a page's request carries. It is not yet known to be valid.
pub(crate) fn request_session(headers: &HeaderMap) -> Option<&str> {
    KEY_VARIABLE.get()?;
    headers.get(SESSION_HEADER)?;
    cookie_value(headers)
}

fn cookie_value(headers: &HeaderMap) -> Option<&str> {
    let name = cookie_name(headers);
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

/// Whether a page's request comes from a signed-in browser.
pub fn signed_in(headers: &HeaderMap) -> bool {
    let Some(secret) = request_session(headers) else {
        return false;
    };
    sessions()
        .lock()
        .is_ok_and(|mut open| open.renew(secret, Instant::now()))
}

/// Start a session. Returns the `Set-Cookie` value for a caller that has shown the key.
pub fn open_session(headers: &HeaderMap) -> Option<String> {
    KEY_VARIABLE.get()?;
    let secret = sessions().lock().ok()?.open(Instant::now());
    Some(set_cookie(headers, &secret, LONGEST.as_secs()))
}

/// End the session of this request. Returns the `Set-Cookie` value that removes it.
pub fn close_session(headers: &HeaderMap) -> String {
    if let (Some(secret), Ok(mut open)) = (request_session(headers), sessions().lock()) {
        open.close(secret);
    }
    set_cookie(headers, "", 0)
}

fn set_cookie(headers: &HeaderMap, value: &str, seconds: u64) -> String {
    let encrypted = headers
        .get(header::ORIGIN)
        .is_some_and(|origin| origin.as_bytes().starts_with(b"https://"));
    let secure = if encrypted { "; Secure" } else { "" };
    let name = cookie_name(headers);
    format!("{name}={value}; Path=/api; Max-Age={seconds}; HttpOnly; SameSite=Strict{secure}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_ends_when_unused_and_after_a_week() {
        let start = Instant::now();
        let mut open = Sessions::default();
        let secret = open.open(start);
        assert!(!open.renew("made-up", start));
        assert!(open.renew(&secret, start + IDLE / 2));
        assert!(open.renew(&secret, start + IDLE));
        assert!(!open.renew(&secret, start + IDLE * 2));

        let secret = open.open(start);
        let mut now = start;
        while now < start + LONGEST - IDLE / 2 {
            assert!(open.renew(&secret, now));
            now += IDLE / 2;
        }
        assert!(!open.renew(&secret, start + LONGEST));
    }

    #[test]
    fn signing_out_ends_only_that_session() {
        let now = Instant::now();
        let mut open = Sessions::default();
        let (one, other) = (open.open(now), open.open(now));
        open.close(&one);
        assert!(!open.renew(&one, now));
        assert!(open.renew(&other, now));
    }

    #[test]
    fn there_is_a_limit_on_open_sessions() {
        let now = Instant::now();
        let mut open = Sessions::default();
        let first = open.open(now);
        for _ in 0..MOST {
            open.open(now + Duration::from_secs(1));
        }
        assert_eq!(open.0.len(), MOST);
        assert!(!open.renew(&first, now));
    }

    #[test]
    fn the_cookie_is_closed_to_scripts_and_named_by_port() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "localhost:8100".parse().unwrap());
        let cookie = set_cookie(&headers, "x", 5);
        assert!(cookie.starts_with("tendwright_session_8100=x; Path=/api;"));
        assert!(cookie.contains("HttpOnly; SameSite=Strict"));
        assert!(!cookie.contains("Secure"));

        headers.insert(header::HOST, "hive.example".parse().unwrap());
        headers.insert(header::ORIGIN, "https://hive.example".parse().unwrap());
        let cookie = set_cookie(&headers, "x", 5);
        assert!(cookie.starts_with("tendwright_session=x;") && cookie.ends_with("; Secure"));

        headers.insert(header::COOKIE, "a=b; tendwright_session=y".parse().unwrap());
        assert_eq!(cookie_value(&headers), Some("y"));
    }
}
