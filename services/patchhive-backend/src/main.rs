const SUITE_KEY_VARIABLE: &str = "PATCHHIVE_SUITE_API_KEY_HASH";

// Suite-layer operator auth, generated from the same builder every product uses so
// there is one auth model in the codebase rather than two. Product routers keep
// their own guards; this protects the suite API in front of them.
patchhive_product_core::define_api_key_auth_module! {
    pub mod auth {
        patchhive_product_core::auth::ApiKeyAuthConfig::new(
            crate::SUITE_KEY_VARIABLE,
            "ph-suite-",
        )
        .with_unauthorized_message(
            "Unauthorized — provide X-API-Key. Generate the first key from localhost via POST /api/auth/generate-key.",
        )
        .with_public_paths(crate::suite_public_paths())
    }
}

/// Paths served without an operator key.
///
/// Suite routes only — product routes are not gated by this layer at all, so they
/// need no entries here. Health and the auth bootstrap trio stay open so an
/// unconfigured suite can be inspected and bootstrapped.
fn suite_public_paths() -> Vec<String> {
    [
        "/",
        "/health",
        "/api/health",
        "/api/auth/status",
        "/api/auth/login",
        "/api/auth/logout",
        "/api/auth/generate-key",
    ]
    .iter()
    .map(|path| path.to_string())
    .collect()
}

mod ai_gateway_process;
mod config;
mod container;
mod db;
mod models;
include!(concat!(env!("OUT_DIR"), "/product_inventory.rs"));
mod products;
mod registry;
mod routes;
mod serve;
#[cfg(feature = "hive-core")]
mod setup;
mod state;
mod web;

use anyhow::Result;
use axum::Router;
use config::Config;
use std::sync::Arc;
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use crate::state::AppState;

#[tokio::main]
async fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        return container::healthcheck().await;
    }
    init_tracing();

    let config = Config::from_env()?;
    patchhive_product_core::github_api::check_github_api_setting()?;
    let bind_addr = config.bind_addr;
    let mut ai_gateway = ai_gateway_process::LocalAiGatewayProcess::start().await?;
    // A build with HiveCore is Tendwright, whose key opens every product. Each product looks
    // at its sign-in when it starts, so this comes first.
    #[cfg(feature = "hive-core")]
    patchhive_product_core::suite_sign_in::enable(SUITE_KEY_VARIABLE);
    products::init_enabled_products(&config).await?;
    let selected = products::selected(&config);
    anyhow::ensure!(
        selected.count > 0,
        "PATCHHIVE_PRODUCTS selects no product that this build contains"
    );
    container::announce_setup_code(&selected);
    let state = Arc::new(AppState::new(config)?);

    // Auth is applied inside routes::router, to the suite routes only.
    let app = Router::new()
        .merge(routes::router(state))
        .layer(patchhive_product_core::startup::cors_layer());

    let listener = tokio::net::TcpListener::bind(bind_addr).await?;
    info!(%bind_addr, "patchhive-backend listening");
    // HiveCore first looked before the products could answer.
    #[cfg(feature = "hive-core")]
    hive_core::refresh_suite_soon();

    let served = serve::until_shutdown(listener, app, shutdown_signal(), SHUTDOWN_GRACE).await;
    ai_gateway.shutdown().await;
    Ok(served?)
}

/// Shorter than Docker's 10-second stop timeout, so the gateway child is always reaped.
const SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(8);

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "failed to install Ctrl+C shutdown handler");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => tracing::error!(%error, "failed to install SIGTERM shutdown handler"),
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
    info!("patchhive-backend shutdown requested");
}

fn init_tracing() {
    // The default used to be `patchhive_backend=info`, which enabled this crate and
    // nothing else. Every product engine compiled in-process — and the shared crates
    // underneath them — had its logs discarded, so startup diagnostics, migration
    // reports and repository-policy conflict warnings were emitted into a filter that
    // dropped them. A warning nobody can see is worse than no warning: it reads as
    // "nothing happened".
    //
    // `info` is the floor for everything, with the noisy dependencies that motivated
    // a narrow filter in the first place named explicitly. RUST_LOG still overrides.
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("info,hyper=warn,rustls=warn,h2=warn,reqwest=warn,sqlx=warn")
    });

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .init();
}
