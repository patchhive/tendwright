use anyhow::Result;

use crate::{
    config::{Config, Registration, SignIn, Watched},
    db::RegistryStore,
};

pub struct AppState {
    pub store: RegistryStore,
    pub registration: Registration,
    pub opt_out_sync_key: Option<String>,
    pub sign_in: Option<SignIn>,
    pub watched: Option<Watched>,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn new(config: Config) -> Result<Self> {
        let store = RegistryStore::new(config.db_path.clone());
        store.init()?;
        Ok(Self {
            store,
            registration: config.registration,
            opt_out_sync_key: config.opt_out_sync_key,
            sign_in: config.sign_in,
            watched: config.watched,
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .build()?,
        })
    }
}
