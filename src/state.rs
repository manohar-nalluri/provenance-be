use std::sync::Arc;

use mongodb::Database;

use crate::config::Config;

/// Shared, cheaply clonable application state.
#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub config: Arc<Config>,
}
