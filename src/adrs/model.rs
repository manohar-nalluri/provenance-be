//! ADR stored form and its API view.

use chrono::{DateTime, Utc};
use mongodb::bson::{self, oid::ObjectId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Where an ADR stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pending,
    Accepted,
    Rejected,
    /// Set only by the server when a newer ADR Supersedes this one (except in the Initial Upload).
    Superseded,
}

/// An ADR as stored in the `adrs` collection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdrDoc {
    pub project_id: ObjectId,
    pub adr_id: String,
    pub status: Status,
    pub title: String,
    pub problem_statement: String,
    pub decisions_taken: String,
    pub alternate_decisions: String,
    pub consequences: String,
    pub affects: Vec<String>,
    pub concepts: Vec<String>,
    pub rules: Vec<String>,
    pub spec: Option<String>,
    pub supersedes: Vec<String>,
    pub superseded_by: Option<String>,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: bson::DateTime,
    pub updated_at: bson::DateTime,
}

/// An ADR as the Mac app sees it.
#[derive(Debug, Serialize, ToSchema)]
pub struct AdrView {
    /// Server-generated ID of the Project the ADR belongs to.
    #[schema(example = "665f1c2e9b1e8a3d4c5b6a79")]
    pub project_id: String,
    /// Chosen by the Mac app; unique within the Project.
    #[schema(example = "Sam_ADR_001")]
    pub adr_id: String,
    pub status: Status,
    pub title: String,
    /// Markdown.
    pub problem_statement: String,
    /// Markdown.
    pub decisions_taken: String,
    /// Markdown.
    pub alternate_decisions: String,
    /// Markdown.
    pub consequences: String,
    /// Files and folders this ADR governs, relative to the repo root.
    pub affects: Vec<String>,
    pub concepts: Vec<String>,
    pub rules: Vec<String>,
    /// Spec ID of the Spec this ADR came from, e.g. `3fa9c2d1_Spec_004_tax-rounding`.
    pub spec: Option<String>,
    /// ADR IDs this ADR Supersedes.
    pub supersedes: Vec<String>,
    /// ADR ID of the ADR that Superseded this one; set only by the server.
    pub superseded_by: Option<String>,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<AdrDoc> for AdrView {
    fn from(adr: AdrDoc) -> Self {
        Self {
            project_id: adr.project_id.to_hex(),
            adr_id: adr.adr_id,
            status: adr.status,
            title: adr.title,
            problem_statement: adr.problem_statement,
            decisions_taken: adr.decisions_taken,
            alternate_decisions: adr.alternate_decisions,
            consequences: adr.consequences,
            affects: adr.affects,
            concepts: adr.concepts,
            rules: adr.rules,
            spec: adr.spec,
            supersedes: adr.supersedes,
            superseded_by: adr.superseded_by,
            created_by: adr.created_by,
            updated_by: adr.updated_by,
            created_at: millis_to_utc(adr.created_at),
            updated_at: millis_to_utc(adr.updated_at),
        }
    }
}

fn millis_to_utc(at: bson::DateTime) -> DateTime<Utc> {
    // BSON dates are millisecond-precise and always within chrono's range.
    DateTime::from_timestamp_millis(at.timestamp_millis()).unwrap_or_default()
}
