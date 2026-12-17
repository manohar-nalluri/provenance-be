//! MongoDB connection and index setup.

use mongodb::{Client, Database};

/// Connects to MongoDB and returns the configured database.
pub async fn connect(uri: &str, db_name: &str) -> Result<Database, mongodb::error::Error> {
    let client = Client::with_uri_str(uri).await?;
    Ok(client.database(db_name))
}

/// Creates every index the app relies on. Idempotent; called at startup and by the test harness.
pub async fn ensure_indexes(db: &Database) -> Result<(), mongodb::error::Error> {
    crate::users::ensure_indexes(db).await?;
    crate::projects::ensure_indexes(db).await?;
    Ok(())
}
