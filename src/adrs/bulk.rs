//! The ADR part of the Initial Upload (repo ADR 0003); the endpoint lives in `crate::bulk`.
//!
//! The Mac app has already reconciled its local ADRs, so each one is stored exactly as sent,
//! overwriting any ADR with the same ADR ID. No locked-field, status-transition or Supersede
//! rules apply, and neither the Spec nor the Concept tags are checked; only required fields and the
//! Status value are validated.
//!
//! Audit fields are server-owned, as in the single upsert: `created_by`/`updated_by` are not
//! accepted from the client. `updated_by` is the caller and `updated_at` is fresh (so Sync
//! delivers the upload to every linked User); `created_by`/`created_at` are kept from an
//! overwritten ADR, otherwise the caller and now.

use std::collections::HashSet;

use mongodb::{
    Database,
    bson::{self, oid::ObjectId},
};
use serde::Deserialize;
use utoipa::ToSchema;

use super::{
    model::{AdrDoc, AdrView, RuleCheck, Status},
    store,
};
use crate::error::ApiError;

/// One ADR of the Initial Upload, including its ADR ID.
#[derive(Debug, Deserialize, ToSchema)]
pub struct BulkAdrInput {
    /// Chosen by the Mac app; unique within the request.
    pub adr_id: String,
    /// Any Status is accepted, including `superseded`.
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
    #[serde(default)]
    pub affects: Vec<String>,
    /// Concept tags, stored as sent: not checked against the Concept Glossary.
    #[serde(default)]
    pub concepts: Vec<String>,
    #[serde(default)]
    pub rules: Vec<String>,
    /// Rule Checks, stored as sent.
    #[serde(default)]
    pub rule_checks: Vec<RuleCheck>,
    /// Spec ID of the Spec this ADR came from, e.g. `3fa9c2d1_Spec_004_tax-rounding`.
    /// Stored as sent: neither its format nor its existence is checked.
    #[serde(default)]
    pub spec: Option<String>,
    /// ADR IDs this ADR Supersedes, stored as sent.
    #[serde(default)]
    pub supersedes: Vec<String>,
    /// ADR ID of the ADR that Superseded this one, stored as sent.
    #[serde(default)]
    pub superseded_by: Option<String>,
}

/// Stores every ADR exactly as sent, overwriting by ADR ID, in request order.
///
/// Call `validate` first: this writes without checking.
pub async fn store_all(
    db: &Database,
    project_id: ObjectId,
    email: &str,
    inputs: Vec<BulkAdrInput>,
) -> Result<Vec<AdrView>, ApiError> {
    let now = bson::DateTime::now();
    let mut stored = Vec::with_capacity(inputs.len());
    for input in inputs {
        let existing = store::find(db, project_id, &input.adr_id).await?;
        let adr = AdrDoc {
            project_id,
            adr_id: input.adr_id,
            status: input.status,
            title: input.title,
            problem_statement: input.problem_statement,
            decisions_taken: input.decisions_taken,
            alternate_decisions: input.alternate_decisions,
            consequences: input.consequences,
            affects: input.affects,
            concepts: input.concepts,
            rules: input.rules,
            rule_checks: input.rule_checks,
            spec: input.spec,
            supersedes: input.supersedes,
            superseded_by: input.superseded_by,
            created_by: existing
                .as_ref()
                .map_or_else(|| email.to_owned(), |a| a.created_by.clone()),
            updated_by: email.to_owned(),
            created_at: existing.as_ref().map_or(now, |a| a.created_at),
            updated_at: now,
        };
        store::save(db, &adr).await?;
        stored.push(adr.into());
    }
    Ok(stored)
}

/// Rejects the whole request before anything is written.
pub fn validate(inputs: &[BulkAdrInput]) -> Result<(), ApiError> {
    let mut seen = HashSet::new();
    for (i, input) in inputs.iter().enumerate() {
        if input.adr_id.trim().is_empty() || input.adr_id.len() > 200 {
            return Err(invalid(i, "adr_id must be 1-200 characters"));
        }
        if input.title.trim().is_empty() || input.title.len() > 500 {
            return Err(invalid(i, "title must be 1-500 characters"));
        }
        if !seen.insert(input.adr_id.as_str()) {
            return Err(invalid(i, "duplicate adr_id in request"));
        }
    }
    Ok(())
}

fn invalid(index: usize, message: &str) -> ApiError {
    ApiError::InvalidBody(format!("adrs[{index}]: {message}"))
}
