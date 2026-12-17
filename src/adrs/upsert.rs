//! `PUT /projects/{project}/adrs/{adr_id}`: create or update one ADR under the write rules,
//! including Supersede.

use axum::{
    Json,
    extract::{Path, State},
};
use mongodb::bson;
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use validator::Validate;

use super::{
    model::{AdrDoc, AdrView, Status},
    rules, store,
};
use crate::{
    auth::AuthUser,
    error::{ApiError, ErrorResponse},
    extract::ApiJson,
    projects::require_linked_project,
    state::AppState,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(put_adr))
}

/// Every field of an ADR, as sent by the Mac app. The ADR ID comes from the path.
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct AdrInput {
    pub status: Status,
    #[validate(length(min = 1, max = 500))]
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
    /// Repo-relative path or URL of the linked Spec.
    #[serde(default)]
    pub spec: Option<String>,
    /// ADR IDs this ADR Supersedes. Only honored when the ADR is created: every target must be an
    /// Accepted ADR of the same Project; each becomes Superseded by this ADR, atomically.
    #[serde(default)]
    pub supersedes: Vec<String>,
    /// Server-owned. Rejected on create; on update it must be absent or equal the stored value.
    #[serde(default)]
    pub superseded_by: Option<String>,
}

/// Creates the ADR, or updates it if the ADR ID already exists in the Project.
///
/// Pending: every field is editable and Status may move to accepted or rejected.
/// Accepted (and Rejected/Superseded): Status is fixed and only `affects`, `concepts`,
/// `rules` and `spec` may change. Concurrent writes: the last write wins.
#[utoipa::path(
    put,
    path = "/projects/{project}/adrs/{adr_id}",
    tag = "adrs",
    security(("google_id_token" = [])),
    params(
        ("project" = String, Path, description = "Server-generated Project ID"),
        ("adr_id" = String, Path, description = "ADR ID chosen by the Mac app, e.g. Sam_ADR_001"),
    ),
    request_body = AdrInput,
    responses(
        (status = 200, description = "The stored ADR", body = AdrView),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Not linked to the Project (`not_linked`), email not verified or domain not allowed", body = ErrorResponse),
        (status = 404, description = "Unknown Project (`project_not_found`)", body = ErrorResponse),
        (status = 422, description = "Invalid body, initial status, status transition (`invalid_status_transition`), locked field (`adr_locked_field`), `superseded_by`, or Supersede target (`invalid_supersede_target`)", body = ErrorResponse),
    )
)]
async fn put_adr(
    State(state): State<AppState>,
    user: AuthUser,
    Path((project, adr_id)): Path<(String, String)>,
    ApiJson(mut input): ApiJson<AdrInput>,
) -> Result<Json<AdrView>, ApiError> {
    let project_id = require_linked_project(&state, &user, &project).await?;
    input
        .validate()
        .map_err(|e| ApiError::InvalidBody(e.to_string()))?;
    if adr_id.trim().is_empty() || adr_id.len() > 200 {
        return Err(ApiError::InvalidBody(
            "adr_id must be 1-200 characters".into(),
        ));
    }
    // Repeated targets mean the same thing as one.
    let mut seen = std::collections::HashSet::new();
    input
        .supersedes
        .retain(|target| seen.insert(target.clone()));

    let existing = store::find(&state.db, project_id, &adr_id).await?;
    rules::check_write(&adr_id, existing.as_ref(), &input)?;

    let now = bson::DateTime::now();
    let adr = AdrDoc {
        project_id,
        adr_id,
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
        superseded_by: existing.as_ref().and_then(|a| a.superseded_by.clone()),
        created_by: existing
            .as_ref()
            .map_or_else(|| user.email.clone(), |a| a.created_by.clone()),
        updated_by: user.email,
        created_at: existing.as_ref().map_or(now, |a| a.created_at),
        updated_at: now,
    };
    if existing.is_none() && !adr.supersedes.is_empty() {
        store::save_superseding(&state.db, &adr, &adr.supersedes).await?;
    } else {
        store::save(&state.db, &adr).await?;
    }
    Ok(Json(adr.into()))
}
