//! Concept stored form, its API view, and the normalization rule shared by every Concept write.

use chrono::{DateTime, Utc};
use mongodb::bson::{self, oid::ObjectId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Longest Concept name or Alias, in characters, after normalization.
pub const MAX_NAME_CHARS: usize = 100;
/// Most Aliases one Concept may have.
pub const MAX_ALIASES: usize = 50;

/// The key a Concept name or Alias is matched by: trimmed, internal whitespace runs collapsed to
/// one space, lowercased. Must stay identical to the Mac app's Local DB rule.
pub fn normalize(name: &str) -> String {
    collapse_whitespace(name).to_lowercase()
}

/// The display form stored for a name or Alias: trimmed and whitespace-collapsed, case kept.
pub fn display_form(name: &str) -> String {
    collapse_whitespace(name)
}

fn collapse_whitespace(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A Concept as stored in the `concepts` collection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConceptDoc {
    #[serde(rename = "_id")]
    pub id: ObjectId,
    pub project_id: ObjectId,
    /// Display name, as first created. Never renamed.
    pub concept: String,
    /// Display forms of the Aliases.
    pub aliases: Vec<String>,
    /// The normalized name followed by every normalized Alias; unique per Project across Concepts.
    pub keys: Vec<String>,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: bson::DateTime,
    pub updated_at: bson::DateTime,
}

/// A Concept as the Mac app sees it.
#[derive(Debug, Serialize, ToSchema)]
pub struct ConceptView {
    /// Server-generated ID of the Project the Concept belongs to.
    #[schema(example = "665f1c2e9b1e8a3d4c5b6a79")]
    pub project_id: String,
    /// Display name, as first created. Never renamed.
    #[schema(example = "Tax Rounding")]
    pub concept: String,
    /// Other names that resolve to this Concept.
    pub aliases: Vec<String>,
    pub created_by: String,
    /// Who last added Aliases (the creator until then).
    pub updated_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<ConceptDoc> for ConceptView {
    fn from(c: ConceptDoc) -> Self {
        Self {
            project_id: c.project_id.to_hex(),
            concept: c.concept,
            aliases: c.aliases,
            created_by: c.created_by,
            updated_by: c.updated_by,
            created_at: millis_to_utc(c.created_at),
            updated_at: millis_to_utc(c.updated_at),
        }
    }
}

fn millis_to_utc(at: bson::DateTime) -> DateTime<Utc> {
    // BSON dates are millisecond-precise and always within chrono's range.
    DateTime::from_timestamp_millis(at.timestamp_millis()).unwrap_or_default()
}
