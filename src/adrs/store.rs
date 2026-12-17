//! MongoDB persistence for ADRs.

use futures_util::TryStreamExt;
use mongodb::{
    Database, IndexModel,
    bson::{doc, oid::ObjectId},
    options::{IndexOptions, ReplaceOptions},
};

use super::model::AdrDoc;
use crate::error::ApiError;

pub const ADRS: &str = "adrs";

pub async fn ensure_indexes(db: &Database) -> Result<(), mongodb::error::Error> {
    let adrs = db.collection::<AdrDoc>(ADRS);
    adrs.create_index(
        IndexModel::builder()
            .keys(doc! { "project_id": 1, "adr_id": 1 })
            .options(IndexOptions::builder().unique(true).build())
            .build(),
    )
    .await?;
    // Serves Sync.
    adrs.create_index(
        IndexModel::builder()
            .keys(doc! { "project_id": 1, "updated_at": 1 })
            .build(),
    )
    .await?;
    Ok(())
}

pub async fn find(
    db: &Database,
    project_id: ObjectId,
    adr_id: &str,
) -> Result<Option<AdrDoc>, mongodb::error::Error> {
    db.collection::<AdrDoc>(ADRS)
        .find_one(doc! { "project_id": project_id, "adr_id": adr_id })
        .await
}

/// Writes the ADR, replacing any stored ADR with the same (Project, ADR ID). Last write wins.
pub async fn save(db: &Database, adr: &AdrDoc) -> Result<(), mongodb::error::Error> {
    db.collection::<AdrDoc>(ADRS)
        .replace_one(
            doc! { "project_id": adr.project_id, "adr_id": &adr.adr_id },
            adr,
        )
        .with_options(ReplaceOptions::builder().upsert(true).build())
        .await?;
    Ok(())
}

/// Every ADR of the Project, ordered by ADR ID.
pub async fn list_for_project(
    db: &Database,
    project_id: ObjectId,
) -> Result<Vec<AdrDoc>, mongodb::error::Error> {
    db.collection::<AdrDoc>(ADRS)
        .find(doc! { "project_id": project_id })
        .sort(doc! { "adr_id": 1 })
        .await?
        .try_collect()
        .await
}

/// Writes the new ADR and marks every target Superseded by it, all in one transaction.
///
/// A target must exist in the same Project and be Accepted; the check is part of each
/// update's filter, so it holds at write time. Any failure aborts the transaction and
/// leaves every ADR untouched.
pub async fn save_superseding(
    db: &Database,
    adr: &AdrDoc,
    targets: &[String],
) -> Result<(), ApiError> {
    let adrs = db.collection::<AdrDoc>(ADRS);
    let mut session = db.client().start_session().await?;
    session.start_transaction().await?;

    adrs.replace_one(
        doc! { "project_id": adr.project_id, "adr_id": &adr.adr_id },
        adr,
    )
    .with_options(ReplaceOptions::builder().upsert(true).build())
    .session(&mut session)
    .await?;

    for target in targets {
        let result = adrs
            .update_one(
                doc! {
                    "project_id": adr.project_id,
                    "adr_id": target,
                    "status": "accepted",
                },
                doc! { "$set": {
                    "status": "superseded",
                    "superseded_by": &adr.adr_id,
                    "updated_by": &adr.updated_by,
                    "updated_at": adr.updated_at,
                } },
            )
            .session(&mut session)
            .await?;
        if result.matched_count != 1 {
            // Dropping the session without committing aborts the transaction.
            session.abort_transaction().await?;
            return Err(ApiError::InvalidSupersedeTarget(format!(
                "`{target}` does not exist in this Project or is not Accepted"
            )));
        }
    }
    session.commit_transaction().await?;
    Ok(())
}
