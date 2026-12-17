//! MongoDB persistence for Projects and Links.

use futures_util::TryStreamExt;
use mongodb::{
    Database, IndexModel,
    bson::{DateTime, doc, oid::ObjectId},
    options::{IndexOptions, ReturnDocument},
};
use serde::{Deserialize, Serialize};

pub const PROJECTS: &str = "projects";
pub const LINKS: &str = "links";

#[derive(Debug, Serialize, Deserialize)]
pub struct ProjectDoc {
    #[serde(rename = "_id")]
    pub id: ObjectId,
    pub identifier: String,
    pub created_at: DateTime,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LinkDoc {
    pub user_email: String,
    pub project_id: ObjectId,
    pub created_at: DateTime,
}

fn unique(keys: mongodb::bson::Document) -> IndexModel {
    IndexModel::builder()
        .keys(keys)
        .options(IndexOptions::builder().unique(true).build())
        .build()
}

pub async fn ensure_indexes(db: &Database) -> Result<(), mongodb::error::Error> {
    db.collection::<ProjectDoc>(PROJECTS)
        .create_index(unique(doc! { "identifier": 1 }))
        .await?;
    db.collection::<LinkDoc>(LINKS)
        .create_index(unique(doc! { "user_email": 1, "project_id": 1 }))
        .await?;
    Ok(())
}

/// Finds the Project with this identifier, creating it if needed.
pub async fn find_or_create_project(
    db: &Database,
    identifier: &str,
) -> Result<ProjectDoc, mongodb::error::Error> {
    let project = db
        .collection::<ProjectDoc>(PROJECTS)
        .find_one_and_update(
            doc! { "identifier": identifier },
            doc! { "$setOnInsert": { "created_at": DateTime::now() } },
        )
        .upsert(true)
        .return_document(ReturnDocument::After)
        .await?;
    // With `upsert` and `ReturnDocument::After` the server always returns the document.
    project.ok_or_else(|| mongodb::error::Error::custom("upsert returned no document".to_owned()))
}

/// Creates the Link if it doesn't exist yet.
pub async fn ensure_link(
    db: &Database,
    user_email: &str,
    project_id: ObjectId,
) -> Result<(), mongodb::error::Error> {
    db.collection::<LinkDoc>(LINKS)
        .update_one(
            doc! { "user_email": user_email, "project_id": project_id },
            doc! { "$setOnInsert": { "created_at": DateTime::now() } },
        )
        .upsert(true)
        .await?;
    Ok(())
}

pub async fn remove_link(
    db: &Database,
    user_email: &str,
    project_id: ObjectId,
) -> Result<(), mongodb::error::Error> {
    db.collection::<LinkDoc>(LINKS)
        .delete_one(doc! { "user_email": user_email, "project_id": project_id })
        .await?;
    Ok(())
}

/// The IDs of every Project the User has a Link to.
pub async fn linked_project_ids(
    db: &Database,
    user_email: &str,
) -> Result<Vec<ObjectId>, mongodb::error::Error> {
    let links: Vec<LinkDoc> = db
        .collection::<LinkDoc>(LINKS)
        .find(doc! { "user_email": user_email })
        .await?
        .try_collect()
        .await?;
    Ok(links.into_iter().map(|l| l.project_id).collect())
}

pub async fn projects_by_ids(
    db: &Database,
    ids: &[ObjectId],
) -> Result<Vec<ProjectDoc>, mongodb::error::Error> {
    db.collection::<ProjectDoc>(PROJECTS)
        .find(doc! { "_id": { "$in": ids } })
        .sort(doc! { "identifier": 1 })
        .await?
        .try_collect()
        .await
}

pub async fn is_linked(
    db: &Database,
    user_email: &str,
    project_id: ObjectId,
) -> Result<bool, mongodb::error::Error> {
    Ok(db
        .collection::<LinkDoc>(LINKS)
        .count_documents(doc! { "user_email": user_email, "project_id": project_id })
        .limit(1)
        .await?
        > 0)
}

pub async fn project_exists(
    db: &Database,
    project_id: ObjectId,
) -> Result<bool, mongodb::error::Error> {
    Ok(db
        .collection::<ProjectDoc>(PROJECTS)
        .count_documents(doc! { "_id": project_id })
        .limit(1)
        .await?
        > 0)
}
