//! `POST /projects/{project}/bulk`: the Initial Upload (repo ADR 0003).
//!
//! Carries a Project's existing Specs, Concepts and ADRs in one request. The whole request is
//! validated before anything is written (422, nothing stored). Writes then go Specs, then
//! Concepts, then ADRs, so everything an ADR cites exists before it. The client is trusted: an
//! ADR's Spec and Concept tags are not checked. Not transactional: writes before a failure stay,
//! and every write is idempotent so the client can fix the request and resend it.

use std::collections::{HashMap, HashSet};

use axum::{
    Json,
    extract::{DefaultBodyLimit, Path, State},
};
use mongodb::{
    Database,
    bson::{self, oid::ObjectId},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    adrs::{self, AdrView, BulkAdrInput},
    auth::AuthUser,
    concepts::{self, ConceptInput, ConceptView, MergeOutcome},
    error::{ApiError, ErrorResponse},
    extract::ApiJson,
    projects::require_linked_project,
    specs::{self, SpecDoc, SpecView},
    state::AppState,
};

/// Largest Initial Upload request body: many Specs of up to 1 MiB each, JSON-escaped.
pub const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(bulk_upload))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

/// A Project's existing history. Every list may be omitted.
#[derive(Debug, Deserialize, ToSchema)]
pub struct BulkRequest {
    /// Written first, overwriting by Spec ID; Spec IDs unique within the request.
    #[serde(default)]
    pub specs: Vec<BulkSpecInput>,
    /// Written second, each merged into the Concept with the same normalized name. No name or
    /// Alias may appear on two Concepts of the request.
    #[serde(default)]
    pub concepts: Vec<BulkConceptInput>,
    /// Written last, overwriting by ADR ID; ADR IDs unique within the request.
    #[serde(default)]
    pub adrs: Vec<BulkAdrInput>,
}

/// One Spec of the Initial Upload.
#[derive(Debug, Deserialize, ToSchema)]
pub struct BulkSpecInput {
    /// Spec ID minted by the Mac app, e.g. `3fa9c2d1_Spec_004_tax-rounding`.
    pub spec_id: String,
    /// 1-500 characters.
    pub title: String,
    /// Markdown; 1 byte to 1 MiB.
    pub content: String,
}

/// One Concept of the Initial Upload.
#[derive(Debug, Deserialize, ToSchema)]
pub struct BulkConceptInput {
    /// Concept name, 1-100 characters after normalization.
    #[schema(example = "Tax Rounding")]
    pub concept: String,
    /// At most 50, each 1-100 characters after normalization.
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// What the Initial Upload stored, each list in request order.
#[derive(Debug, Serialize, ToSchema)]
pub struct BulkResponse {
    pub specs: Vec<SpecView>,
    /// The stored Concepts, including Aliases they already had.
    pub concepts: Vec<ConceptView>,
    pub adrs: Vec<AdrView>,
}

/// Initial Upload: stores a Project's Specs, Concepts and ADRs in one request.
///
/// The whole request is validated first; any failure is a 422 and nothing is stored. Then
/// Specs are written (overwriting by Spec ID), then Concepts (merged into the Concept with the
/// same normalized name), then ADRs (overwriting by ADR ID, exactly as sent). The client is
/// trusted: no ADR write rules apply, and an ADR's Spec and Concept tags are not checked.
/// Not transactional: a 409 leaves the writes before it in place; every write is idempotent,
/// so fix the request and resend it.
///
/// The request body may be at most 64 MiB (larger bodies get 413), and the whole request must
/// finish within the server's 30 s request timeout (408 otherwise); split a larger history
/// into several Initial Uploads.
#[utoipa::path(
    post,
    path = "/projects/{project}/bulk",
    tag = "bulk",
    security(("google_id_token" = [])),
    params(("project" = String, Path, description = "Server-generated Project ID")),
    request_body = BulkRequest,
    responses(
        (status = 200, description = "Everything was stored", body = BulkResponse),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Not linked to the Project (`not_linked`), email not verified or domain not allowed", body = ErrorResponse),
        (status = 404, description = "Unknown Project (`project_not_found`)", body = ErrorResponse),
        (status = 409, description = "A Concept's name or Alias belongs to another Concept (`alias_taken`), or a concurrent write took a Concept to 50 Aliases after the request was checked (`alias_limit_raced`); Specs and Concepts written before it stay, no ADR is written", body = ErrorResponse),
        (status = 422, description = "Nothing is stored. Invalid body, empty or over-long ADR ID or title, or a Spec ID, ADR ID, Concept name or Alias repeated within the request (`invalid_body`); Spec ID (`invalid_spec_id`), title (`invalid_spec_title`) or content (`invalid_spec_content`); Concept name (`invalid_concept_name`) or Alias (`invalid_alias`) outside 1-100 characters after normalization, or more than 50 Aliases on a Concept counting the Aliases it already has (`too_many_aliases`)", body = ErrorResponse),
    )
)]
async fn bulk_upload(
    State(state): State<AppState>,
    user: AuthUser,
    Path(project): Path<String>,
    ApiJson(request): ApiJson<BulkRequest>,
) -> Result<Json<BulkResponse>, ApiError> {
    let project_id = require_linked_project(&state, &user, &project).await?;
    validate_specs(&request.specs)?;
    let concept_inputs = validate_concepts(&request.concepts)?;
    adrs::bulk::validate(&request.adrs)?;
    concepts::check_alias_limits(&state.db, project_id, &concept_inputs).await?;

    let specs = store_specs(&state.db, project_id, &user.email, request.specs).await?;
    let mut concepts = Vec::with_capacity(concept_inputs.len());
    for input in &concept_inputs {
        let (MergeOutcome::Created(c) | MergeOutcome::Merged(c) | MergeOutcome::Unchanged(c)) =
            concepts::merge(&state.db, project_id, input, &user.email)
                .await
                .map_err(|err| match err {
                    // Checked before any write: only a concurrent writer can get here.
                    ApiError::TooManyAliases => ApiError::AliasLimitRaced,
                    err => err,
                })?;
        concepts.push(c.into());
    }
    let adrs = adrs::bulk::store_all(&state.db, project_id, &user.email, request.adrs).await?;
    Ok(Json(BulkResponse {
        specs,
        concepts,
        adrs,
    }))
}

fn validate_specs(inputs: &[BulkSpecInput]) -> Result<(), ApiError> {
    let mut seen = HashSet::new();
    for (i, input) in inputs.iter().enumerate() {
        specs::validate(&input.spec_id, &input.title, &input.content)?;
        if !seen.insert(input.spec_id.as_str()) {
            return Err(ApiError::InvalidBody(format!(
                "specs[{i}]: duplicate spec_id `{}` in request",
                input.spec_id
            )));
        }
    }
    Ok(())
}

/// Checks each Concept's limits, and that no name or Alias appears on two Concepts of the
/// request: merging them would otherwise fail halfway with `alias_taken`.
fn validate_concepts(inputs: &[BulkConceptInput]) -> Result<Vec<ConceptInput>, ApiError> {
    let mut owners: HashMap<String, usize> = HashMap::new();
    let mut validated = Vec::with_capacity(inputs.len());
    for (i, input) in inputs.iter().enumerate() {
        let concept = ConceptInput::new(&input.concept, &input.aliases)?;
        for key in concept.keys() {
            if let Some(other) = owners.insert(key.to_owned(), i) {
                return Err(ApiError::InvalidBody(format!(
                    "concepts[{i}]: `{key}` is also a name or Alias of concepts[{other}]"
                )));
            }
        }
        validated.push(concept);
    }
    Ok(validated)
}

async fn store_specs(
    db: &Database,
    project_id: ObjectId,
    email: &str,
    inputs: Vec<BulkSpecInput>,
) -> Result<Vec<SpecView>, ApiError> {
    let now = bson::DateTime::now();
    let mut stored = Vec::with_capacity(inputs.len());
    for input in inputs {
        let spec = SpecDoc {
            project_id,
            spec_id: input.spec_id,
            title: input.title,
            content: input.content,
            created_by: email.to_owned(),
            created_at: now,
            updated_at: now,
        };
        stored.push(specs::overwrite(db, &spec).await?.into());
    }
    Ok(stored)
}
