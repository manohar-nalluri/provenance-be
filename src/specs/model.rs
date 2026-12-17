//! Spec stored form and its API view.

use chrono::{DateTime, Utc};
use mongodb::bson::{self, oid::ObjectId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A Spec as stored in the `specs` collection. Never changed once created, except by an
/// Initial Upload overwriting it (repo ADR 0003).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecDoc {
    pub project_id: ObjectId,
    pub spec_id: String,
    pub title: String,
    pub content: String,
    pub created_by: String,
    pub created_at: bson::DateTime,
    /// Equals `created_at` unless an Initial Upload overwrote the Spec; exists so Sync uses one
    /// cursor field for every collection.
    pub updated_at: bson::DateTime,
}

/// A Spec as the Mac app sees it.
#[derive(Debug, Serialize, ToSchema)]
pub struct SpecView {
    /// Server-generated ID of the Project the Spec belongs to.
    #[schema(example = "665f1c2e9b1e8a3d4c5b6a79")]
    pub project_id: String,
    /// Chosen by the Mac app; unique within the Project.
    #[schema(example = "3fa9c2d1_Spec_004_tax-rounding")]
    pub spec_id: String,
    pub title: String,
    /// Markdown.
    pub content: String,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    /// Equals `created_at` unless an Initial Upload overwrote the Spec.
    pub updated_at: DateTime<Utc>,
}

impl From<SpecDoc> for SpecView {
    fn from(spec: SpecDoc) -> Self {
        Self {
            project_id: spec.project_id.to_hex(),
            spec_id: spec.spec_id,
            title: spec.title,
            content: spec.content,
            created_by: spec.created_by,
            created_at: millis_to_utc(spec.created_at),
            updated_at: millis_to_utc(spec.updated_at),
        }
    }
}

fn millis_to_utc(at: bson::DateTime) -> DateTime<Utc> {
    // BSON dates are millisecond-precise and always within chrono's range.
    DateTime::from_timestamp_millis(at.timestamp_millis()).unwrap_or_default()
}
