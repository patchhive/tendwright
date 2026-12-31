mod backup;
mod config;
mod contributions;
mod db;
mod fix_lines;
mod later;
mod models;
mod opt_out_page;
mod routes;
mod site;
mod state;
mod stats_pages;

use anyhow::{ensure, Result};
use axum::{middleware, Router};
use config::{Config, Registration};
use patchhive_product_core::{github_api, rate_limit::rate_limit_middleware};
use std::{sync::Arc, time::Duration};
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use crate::state::AppState;

#[tokio::main]
async fn main() -> Result<()> {
    patchhive_product_core::environment::load_patchhive_env()?;
    init_tracing();

    let mut words = std::env::args().skip(1);
    match words.next().as_deref() {
        None => serve().await,
        Some("healthcheck") => healthcheck().await,
        Some("restore") => {
            println!(
                "{}",
                backup::restore(&Config::db_path(), words.next().as_deref())?
            );
            Ok(())
        }
        Some(word) => anyhow::bail!("Unknown command {word}. Use healthcheck or restore [day]"),
    }
}

async fn serve() -> Result<()> {
    github_api::check_github_api_setting()?;
    let config = Config::from_env()?;
    let bind_addr = config.bind_addr;
    if config.registration == Registration::Closed {
        info!("no registration key is set, so installs cannot register");
    }
    if config.sign_in.is_none() {
        tracing::warn!("no GitHub OAuth app is set, so owners cannot opt out on the page");
    }
    let db_path = config.db_path.clone();
    let state = Arc::new(AppState::new(config)?);
    tokio::spawn(backup::every_day(db_path));
    tokio::spawn(contributions::every_hour(state.clone()));

    let app = Router::new()
        .merge(routes::router())
        .layer(patchhive_product_core::startup::cors_layer())
        // The site's own pages answer no other site.
        .merge(site::router())
        .merge(stats_pages::router())
        .merge(opt_out_page::router())
        .layer(middleware::from_fn(rate_limit_middleware))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(bind_addr).await?;
    info!(%bind_addr, "patchhive-registry listening");

    let (stopping, stopped) = tokio::sync::oneshot::channel();
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        shutdown_signal().await;
        let _ = stopping.send(());
    });
    // Docker waits 10 seconds before it kills the program.
    let patience = async {
        let _ = stopped.await;
        tokio::time::sleep(Duration::from_secs(8)).await;
    };
    tokio::select! {
        result = async { server.await } => result?,
        () = patience => tracing::warn!("requests were still open; stopping anyway"),
    }
    Ok(())
}

async fn shutdown_signal() {
    let interrupt = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
    info!("stopping");
}

/// `patchhive-registry healthcheck`: the image has no shell or curl.
async fn healthcheck() -> Result<()> {
    let mut addr = Config::bind_addr()?;
    if addr.ip().is_unspecified() {
        addr.set_ip(if addr.is_ipv4() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            std::net::Ipv6Addr::LOCALHOST.into()
        });
    }
    let status = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()?
        .get(format!("http://{addr}/health"))
        .send()
        .await?
        .status();
    ensure!(status.is_success(), "health is {status}");
    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("patchhive_registry=info,tower_http=info"));

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .init();
}
