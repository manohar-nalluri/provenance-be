//! Users: created automatically on their first authenticated request.

use mongodb::{
    Database, IndexModel,
    bson::{DateTime, doc},
    options::IndexOptions,
};
use serde::{Deserialize, Serialize};

pub const COLLECTION: &str = "users";

#[derive(Debug, Serialize, Deserialize)]
pub struct UserDoc {
    pub email: String,
    pub created_at: DateTime,
}

pub async fn ensure_indexes(db: &Database) -> Result<(), mongodb::error::Error> {
    db.collection::<UserDoc>(COLLECTION)
        .create_index(
            IndexModel::builder()
                .keys(doc! { "email": 1 })
                .options(IndexOptions::builder().unique(true).build())
                .build(),
        )
        .await?;
    Ok(())
}

/// Creates the User if they don't exist yet; a no-op otherwise.
pub async fn ensure_exists(db: &Database, email: &str) -> Result<(), mongodb::error::Error> {
    db.collection::<UserDoc>(COLLECTION)
        .update_one(
            doc! { "email": email },
            doc! { "$setOnInsert": { "created_at": DateTime::now() } },
        )
        .upsert(true)
        .await?;
    Ok(())
}
