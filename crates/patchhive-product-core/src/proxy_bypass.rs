//! Keeps calls to this machine away from an outbound proxy.
//!
//! HTTP clients read `HTTP_PROXY` when they are built. Without an exception, calls
//! between products on this machine, and the service tokens they carry, go to it too.

use std::env;

const LOOPBACK: [&str; 3] = ["localhost", "127.0.0.0/8", "::1"];

/// Add this machine to `NO_PROXY`. Runs while configuration loads, before any client exists.
pub(crate) fn exempt_loopback() {
    exempt(LOOPBACK);
}

/// Also reach this runtime directly at the address its own engines call.
///
/// An `https` address is left alone: a proxy only relays those bytes, and it may be
/// the only way to reach a public name.
pub fn exempt_runtime_address(base_url: &str) {
    let Ok(url) = reqwest::Url::parse(base_url) else {
        return;
    };
    if let (true, Some(host)) = (url.scheme() == "http", url.host_str()) {
        exempt([host.trim_matches(['[', ']'])]);
    }
}

fn exempt<const N: usize>(hosts: [&str; N]) {
    let current = ["NO_PROXY", "no_proxy"]
        .iter()
        .find_map(|name| env::var(name).ok().filter(|value| !value.trim().is_empty()))
        .unwrap_or_default();
    env::set_var("NO_PROXY", with_hosts(&current, &hosts));
}

fn with_hosts(current: &str, hosts: &[&str]) -> String {
    let mut entries: Vec<&str> = current
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect();
    for host in hosts {
        if !entries.contains(host) {
            entries.push(host);
        }
    }
    entries.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        process::Command,
        thread,
    };

    const CHILD: &str = "PATCHHIVE_TEST_PROXY_CHILD";

    #[test]
    fn existing_exceptions_are_kept_once() {
        assert_eq!(
            with_hosts(" internal.example , ::1,", &LOOPBACK),
            "internal.example,::1,localhost,127.0.0.0/8"
        );
    }

    /// Answers every request with `body`, as a proxy or as a local product.
    fn answer(bind: &str, body: &'static str) -> Option<u16> {
        let listener = TcpListener::bind(bind).ok()?;
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0; 2048]);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Some(port)
    }

    /// The environment is shared by every test in a process, so this one gets its own.
    #[test]
    fn local_calls_skip_the_proxy_and_outside_calls_use_it() {
        if env::var_os(CHILD).is_none() {
            let proxy = answer("127.0.0.1:0", "proxy").unwrap();
            let output = Command::new(env::current_exe().unwrap())
                .args(["--exact", "--nocapture"])
                .arg("proxy_bypass::tests::local_calls_skip_the_proxy_and_outside_calls_use_it")
                .current_dir(env::temp_dir())
                .env_remove("PATCHHIVE_ENV_FILE")
                .env_remove("ALL_PROXY")
                .env_remove("all_proxy")
                .env_remove("NO_PROXY")
                .env("HTTP_PROXY", format!("http://127.0.0.1:{proxy}"))
                .env("no_proxy", "direct.invalid")
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        crate::environment::load_patchhive_env().unwrap();
        exempt_runtime_address("http://runtime.invalid:8100");
        exempt_runtime_address("https://public.invalid");
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let http = reqwest::Client::new();
            let get = |url: String| {
                let http = http.clone();
                async move { http.get(url).send().await?.text().await }
            };
            for (bind, host) in [
                ("127.0.0.1:0", "127.0.0.1"),
                ("127.0.0.1:0", "localhost"),
                ("[::1]:0", "[::1]"),
            ] {
                // A container may have no IPv6 loopback.
                let Some(port) = answer(bind, "local") else {
                    continue;
                };
                let body = get(format!("http://{host}:{port}/")).await.unwrap();
                assert_eq!(body, "local", "{host}");
            }
            for host in ["outside.invalid", "public.invalid"] {
                assert_eq!(get(format!("http://{host}/")).await.unwrap(), "proxy");
            }
            for host in ["direct.invalid", "runtime.invalid"] {
                assert!(get(format!("http://{host}/")).await.is_err(), "{host}");
            }
        });
    }
}
