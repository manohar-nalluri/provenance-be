//! Concepts and their Aliases: the Project's Concept Glossary.
//!
//! Every Concept name and Alias shares one namespace per Project, compared by `normalize`.
//! The namespace is enforced by a unique multikey index on (`project_id`, `keys`).
//!
//! Reusable pieces for other writers (ADR tag validation, Initial Upload):
//! - `normalize`: the key a name or Alias is matched by.
//! - `resolve`: the Concept a tag names, if any.
//! - `ConceptInput` + `merge`: validated create-or-merge with `alias_taken` on collision.

mod model;
mod store;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

pub use model::{ConceptDoc, ConceptView, MAX_ALIASES, MAX_NAME_CHARS, display_form, normalize};
pub use store::{
    CONCEPTS, ConceptInput, MergeOutcome, check_alias_limits, ensure_indexes, list_for_project,
    merge, resolve,
};

use crate::{
    auth::AuthUser,
    error::{ApiError, ErrorResponse},
    extract::ApiJson,
    projects::require_linked_project,
    state::AppState,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(put_concept))
        .routes(routes!(list_concepts))
}

/// Aliases to give the Concept named in the path.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ConceptRequest {
    /// Other names for the Concept. Ones it already has are ignored.
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// Creates a Concept, or adds Aliases to the Concept with the same name.
///
/// Names and Aliases are compared after normalization (trim, collapse whitespace, lowercase),
/// so `Tax  rounding` names the Concept `Tax Rounding`. A Concept keeps the display name it was
/// created with. A name or Alias that belongs to a different Concept is refused with 409
/// `alias_taken` (its `details` give the `key` and the owning `concept`) and nothing is written.
/// A request that adds nothing new is a 200 and leaves `updated_by`/`updated_at` alone.
#[utoipa::path(
    put,
    path = "/projects/{project}/concepts/{concept}",
    tag = "concepts",
    security(("google_id_token" = [])),
    params(
        ("project" = String, Path, description = "Server-generated Project ID"),
        ("concept" = String, Path, description = "URL-encoded Concept name, e.g. Tax%20Rounding"),
    ),
    request_body = ConceptRequest,
    responses(
        (status = 201, description = "The Concept was created", body = ConceptView),
        (status = 200, description = "The Concept existed; it now has every requested Alias", body = ConceptView),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Not linked to the Project (`not_linked`), email not verified or domain not allowed", body = ErrorResponse),
        (status = 404, description = "Unknown Project (`project_not_found`)", body = ErrorResponse),
        (status = 409, description = "A name or Alias belongs to another Concept (`alias_taken`)", body = ErrorResponse),
        (status = 422, description = "Invalid body (`invalid_body`), name (`invalid_concept_name`) or Alias (`invalid_alias`) outside 1-100 characters after normalization, or more than 50 Aliases (`too_many_aliases`)", body = ErrorResponse),
    )
)]
async fn put_concept(
    State(state): State<AppState>,
    user: AuthUser,
    Path((project, concept)): Path<(String, String)>,
    ApiJson(body): ApiJson<ConceptRequest>,
) -> Result<(StatusCode, Json<ConceptView>), ApiError> {
    let project_id = require_linked_project(&state, &user, &project).await?;
    let input = ConceptInput::new(&concept, &body.aliases)?;
    let (status, concept) = match merge(&state.db, project_id, &input, &user.email).await? {
        MergeOutcome::Created(c) => (StatusCode::CREATED, c),
        MergeOutcome::Merged(c) | MergeOutcome::Unchanged(c) => (StatusCode::OK, c),
    };
    Ok((status, Json(concept.into())))
}

/// Lists the Project's Concept Glossary: every Concept with its Aliases.
#[utoipa::path(
    get,
    path = "/projects/{project}/concepts",
    tag = "concepts",
    security(("google_id_token" = [])),
    params(("project" = String, Path, description = "Server-generated Project ID")),
    responses(
        (status = 200, description = "Every Concept of the Project, ordered by normalized name", body = Vec<ConceptView>),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Not linked to the Project (`not_linked`), email not verified or domain not allowed", body = ErrorResponse),
        (status = 404, description = "Unknown Project (`project_not_found`)", body = ErrorResponse),
    )
)]
async fn list_concepts(
    State(state): State<AppState>,
    user: AuthUser,
    Path(project): Path<String>,
) -> Result<Json<Vec<ConceptView>>, ApiError> {
    let project_id = require_linked_project(&state, &user, &project).await?;
    let concepts = list_for_project(&state.db, project_id).await?;
    Ok(Json(concepts.into_iter().map(ConceptView::from).collect()))
}
