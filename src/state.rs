use std::sync::Arc;

use mongodb::Database;

use crate::{auth::KeyStore, config::Config};

/// Shared, cheaply clonable application state.
#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub config: Arc<Config>,
    pub keys: Arc<KeyStore>,
}

impl AppState {
    pub fn new(db: Database, config: Config) -> Self {
        let keys = Arc::new(KeyStore::new(config.key_source.clone()));
        Self {
            db,
            config: Arc::new(config),
            keys,
        }
    }
}
