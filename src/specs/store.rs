//! MongoDB persistence for Specs.

use futures_util::TryStreamExt;
use mongodb::{
    Database, IndexModel,
    bson::{doc, oid::ObjectId},
    options::IndexOptions,
};

use super::model::SpecDoc;

pub const SPECS: &str = "specs";

pub async fn ensure_indexes(db: &Database) -> Result<(), mongodb::error::Error> {
    let specs = db.collection::<SpecDoc>(SPECS);
    specs
        .create_index(
            IndexModel::builder()
                .keys(doc! { "project_id": 1, "spec_id": 1 })
                .options(IndexOptions::builder().unique(true).build())
                .build(),
        )
        .await?;
    // Serves Sync.
    specs
        .create_index(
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
    spec_id: &str,
) -> Result<Option<SpecDoc>, mongodb::error::Error> {
    db.collection::<SpecDoc>(SPECS)
        .find_one(doc! { "project_id": project_id, "spec_id": spec_id })
        .await
}

/// Inserts the Spec unless one with the same (Project, Spec ID) exists.
/// Returns the stored Spec and whether this call created it.
pub async fn insert_or_get(
    db: &Database,
    spec: &SpecDoc,
) -> Result<(SpecDoc, bool), mongodb::error::Error> {
    let specs = db.collection::<SpecDoc>(SPECS);
    match specs.insert_one(spec).await {
        Ok(_) => Ok((spec.clone(), true)),
        Err(err) if is_duplicate_key(&err) => {
            // A concurrent or earlier upload holds the Spec ID; it is never deleted, so it exists.
            let stored = find(db, spec.project_id, &spec.spec_id).await?.ok_or(err)?;
            Ok((stored, false))
        }
        Err(err) => Err(err),
    }
}

/// Every Spec of the Project, ordered by Spec ID.
pub async fn list_for_project(
    db: &Database,
    project_id: ObjectId,
) -> Result<Vec<SpecDoc>, mongodb::error::Error> {
    db.collection::<SpecDoc>(SPECS)
        .find(doc! { "project_id": project_id })
        .sort(doc! { "spec_id": 1 })
        .await?
        .try_collect()
        .await
}

fn is_duplicate_key(err: &mongodb::error::Error) -> bool {
    use mongodb::error::{ErrorKind, WriteFailure};
    matches!(
        err.kind.as_ref(),
        ErrorKind::Write(WriteFailure::WriteError(e)) if e.code == 11000
    )
}
