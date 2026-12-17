//! `POST /projects/{project}/adrs/bulk`: the Initial Upload (repo ADR 0003).
//!
//! The Mac app has already reconciled its local ADRs, so each one is stored exactly as sent,
//! overwriting any ADR with the same ADR ID. No locked-field, status-transition or Supersede
//! rules apply; only required fields and the Status value are validated.
//!
//! Audit fields are server-owned, as in the single upsert: `created_by`/`updated_by` are not
//! accepted from the client. `updated_by` is the caller and `updated_at` is fresh (so Sync
//! delivers the upload to every linked User); `created_by`/`created_at` are kept from an
//! overwritten ADR, otherwise the caller and now.

use std::collections::HashSet;

use axum::{
    Json,
    extract::{Path, State},
};
use mongodb::bson;
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::{
    model::{AdrDoc, AdrView, Status},
    store,
};
use crate::{
    auth::AuthUser,
    error::{ApiError, ErrorResponse},
    extract::ApiJson,
    projects::require_linked_project,
    state::AppState,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(bulk_upload))
}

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
    #[serde(default)]
    pub concepts: Vec<String>,
    #[serde(default)]
    pub rules: Vec<String>,
    /// Spec ID of the Spec this ADR came from, e.g. `3fa9c2d1_Spec_004_tax-rounding`.
    #[serde(default)]
    pub spec: Option<String>,
    /// ADR IDs this ADR Supersedes, stored as sent.
    #[serde(default)]
    pub supersedes: Vec<String>,
    /// ADR ID of the ADR that Superseded this one, stored as sent.
    #[serde(default)]
    pub superseded_by: Option<String>,
}

/// Initial Upload: stores every ADR exactly as sent, overwriting by ADR ID.
///
/// No write rules apply (locked fields, Status transitions, Supersede targets). Only required
/// fields and the Status value are validated; if any item is invalid nothing is stored.
/// `created_by`, `updated_by` and the timestamps are set by the server.
#[utoipa::path(
    post,
    path = "/projects/{project}/adrs/bulk",
    tag = "adrs",
    security(("google_id_token" = [])),
    params(("project" = String, Path, description = "Server-generated Project ID")),
    request_body = Vec<BulkAdrInput>,
    responses(
        (status = 200, description = "The stored ADRs, in request order", body = Vec<AdrView>),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Not linked to the Project (`not_linked`), email not verified or domain not allowed", body = ErrorResponse),
        (status = 404, description = "Unknown Project (`project_not_found`)", body = ErrorResponse),
        (status = 422, description = "Missing required field, invalid Status, empty or duplicate ADR ID (`invalid_body`); nothing is stored", body = ErrorResponse),
    )
)]
async fn bulk_upload(
    State(state): State<AppState>,
    user: AuthUser,
    Path(project): Path<String>,
    ApiJson(inputs): ApiJson<Vec<BulkAdrInput>>,
) -> Result<Json<Vec<AdrView>>, ApiError> {
    let project_id = require_linked_project(&state, &user, &project).await?;
    validate(&inputs)?;

    let now = bson::DateTime::now();
    let mut stored = Vec::with_capacity(inputs.len());
    for input in inputs {
        let existing = store::find(&state.db, project_id, &input.adr_id).await?;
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
            spec: input.spec,
            supersedes: input.supersedes,
            superseded_by: input.superseded_by,
            created_by: existing
                .as_ref()
                .map_or_else(|| user.email.clone(), |a| a.created_by.clone()),
            updated_by: user.email.clone(),
            created_at: existing.as_ref().map_or(now, |a| a.created_at),
            updated_at: now,
        };
        store::save(&state.db, &adr).await?;
        stored.push(adr.into());
    }
    Ok(Json(stored))
}

/// Rejects the whole request before anything is written.
fn validate(inputs: &[BulkAdrInput]) -> Result<(), ApiError> {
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
