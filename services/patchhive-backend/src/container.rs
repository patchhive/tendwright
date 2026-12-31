//! What a container needs that a source checkout does not. Each part is off unless the
//! image asks for it.

use std::{env, io::ErrorKind, path::Path, time::Duration};

use anyhow::{ensure, Context, Result};

use crate::{config::Config, products::Selected};

fn enabled(name: &str) -> bool {
    env::var(name).is_ok_and(|value| value.trim().eq_ignore_ascii_case("true"))
}

/// A new data volume has no settings file yet, and a named file that is missing is
/// otherwise a startup error.
pub fn create_missing_settings_file() -> Result<()> {
    if !enabled("PATCHHIVE_ENV_FILE_CREATE") {
        return Ok(());
    }
    let path = env::var("PATCHHIVE_ENV_FILE")
        .context("PATCHHIVE_ENV_FILE_CREATE needs PATCHHIVE_ENV_FILE to name the file")?;
    create_private_file(Path::new(&path)).with_context(|| {
        format!("Could not create {path}. Check that the data volume is writable by this user")
    })
}

fn create_private_file(path: &Path) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(path) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

/// Print the setup code while there is still a first key to create. Tendwright has one key
/// for everything. A product that runs alone has its own.
pub fn announce_setup_code(selected: &Selected) {
    if !enabled("PATCHHIVE_SETUP_CODE_IN_LOG") {
        return;
    }
    let waiting = match cfg!(feature = "hive-core") {
        true if crate::auth::auth_enabled() => Vec::new(),
        true => vec!["Tendwright"],
        false => selected.without_key.clone(),
    };
    if waiting.is_empty() {
        return;
    }
    tracing::warn!(
        "No key yet for: {}. To create one, open the page and enter setup code {}",
        waiting.join(", "),
        patchhive_product_core::auth::issue_setup_code()
    );
}

/// `patchhive-backend healthcheck`: the small base image has no shell or curl.
pub async fn healthcheck() -> Result<()> {
    let mut addr = Config::bind_addr()?;
    if addr.ip().is_unspecified() {
        addr.set_ip(match addr {
            std::net::SocketAddr::V4(_) => std::net::Ipv4Addr::LOCALHOST.into(),
            std::net::SocketAddr::V6(_) => std::net::Ipv6Addr::LOCALHOST.into(),
        });
    }
    let response = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()?
        .get(format!("http://{addr}/api/health"))
        .send()
        .await?;
    ensure!(
        response.status().is_success(),
        "health is {}",
        response.status()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::create_private_file;

    #[test]
    fn an_existing_settings_file_is_kept() {
        let path = env!("CARGO_PKG_NAME").to_string() + &format!("-{}.env", std::process::id());
        let path = std::env::temp_dir().join(path);
        create_private_file(&path).expect("create");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::write(&path, "KEY=1\n").unwrap();
        create_private_file(&path).expect("already there");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "KEY=1\n");
        std::fs::remove_file(path).unwrap();
        assert!(create_private_file(std::path::Path::new("/nonexistent/x.env")).is_err());
    }
}
