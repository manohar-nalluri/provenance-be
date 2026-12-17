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

/// Stores the Spec, replacing the title and content of an existing Spec with the same Spec ID
/// (Initial Upload only, per repo ADR 0003). A replaced Spec keeps its creator and `created_at`
/// and gets a fresh `updated_at` so Sync delivers it; an identical Spec is left untouched.
pub async fn overwrite(db: &Database, spec: &SpecDoc) -> Result<SpecDoc, mongodb::error::Error> {
    let (mut stored, created) = insert_or_get(db, spec).await?;
    if created || (stored.title == spec.title && stored.content == spec.content) {
        return Ok(stored);
    }
    db.collection::<SpecDoc>(SPECS)
        .update_one(
            doc! { "project_id": spec.project_id, "spec_id": &spec.spec_id },
            doc! { "$set": {
                "title": &spec.title,
                "content": &spec.content,
                "updated_at": spec.updated_at,
            } },
        )
        .await?;
    stored.title.clone_from(&spec.title);
    stored.content.clone_from(&spec.content);
    stored.updated_at = spec.updated_at;
    Ok(stored)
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
