//! MongoDB connection and index setup.

use mongodb::{Client, Database, options::ClientOptions};

/// Connects to MongoDB and returns the configured database.
pub async fn connect(uri: &str, db_name: &str) -> Result<Database, mongodb::error::Error> {
    let mut options = ClientOptions::parse(uri).await?;
    options.max_pool_size.get_or_insert(10);
    let client = Client::with_options(options)?;
    Ok(client.database(db_name))
}

/// Creates every index the app relies on. Idempotent; called at startup and by the test harness.
pub async fn ensure_indexes(db: &Database) -> Result<(), mongodb::error::Error> {
    crate::users::ensure_indexes(db).await?;
    crate::projects::ensure_indexes(db).await?;
    crate::adrs::ensure_indexes(db).await?;
    crate::specs::ensure_indexes(db).await?;
    crate::concepts::ensure_indexes(db).await?;
    Ok(())
}
