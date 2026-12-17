//! `PUT`/`GET /projects/{project}/specs[/{spec_id}]`.

use axum::{
    Json,
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
};
use mongodb::bson;
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::{
    model::{SpecDoc, SpecView},
    spec_id::is_valid_spec_id,
    store,
};
use crate::{
    auth::AuthUser,
    error::{ApiError, ErrorResponse},
    extract::ApiJson,
    projects::require_linked_project,
    state::AppState,
};

const MAX_TITLE_CHARS: usize = 500;
const MAX_CONTENT_BYTES: usize = 1024 * 1024;

/// Largest Spec request body: a 1 MiB Spec still fits after JSON escaping (every `"` or `\`
/// doubles), above axum's default 2 MiB.
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(put_spec, get_spec))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .routes(routes!(list_specs))
}

/// A Spec as uploaded by the Mac app. The Spec ID comes from the path.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SpecInput {
    /// 1-500 characters.
    pub title: String,
    /// Markdown; 1 byte to 1 MiB.
    pub content: String,
}

/// Checks the Spec ID format and the title and content lengths; 422 on violation.
pub fn validate(spec_id: &str, title: &str, content: &str) -> Result<(), ApiError> {
    if !is_valid_spec_id(spec_id) {
        return Err(ApiError::InvalidSpecId(spec_id.to_owned()));
    }
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err(ApiError::InvalidSpecTitle);
    }
    if content.is_empty() || content.len() > MAX_CONTENT_BYTES {
        return Err(ApiError::InvalidSpecContent);
    }
    Ok(())
}

/// Uploads a Spec. Specs are never changed once created. The request body may be at most
/// 4 MiB (larger bodies get 413), enough for 1 MiB of content after JSON escaping.
#[utoipa::path(
    put,
    path = "/projects/{project}/specs/{spec_id}",
    tag = "specs",
    security(("google_id_token" = [])),
    params(
        ("project" = String, Path, description = "Server-generated Project ID"),
        ("spec_id" = String, Path, description = "Spec ID minted by the Mac app, e.g. 3fa9c2d1_Spec_004_tax-rounding"),
    ),
    request_body = SpecInput,
    responses(
        (status = 201, description = "The Spec was created", body = SpecView),
        (status = 200, description = "A Spec with this ID and identical title and content already exists (safe retry); returns it", body = SpecView),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Not linked to the Project (`not_linked`), email not verified or domain not allowed", body = ErrorResponse),
        (status = 404, description = "Unknown Project (`project_not_found`)", body = ErrorResponse),
        (status = 422, description = "Invalid body (`invalid_body`), Spec ID (`invalid_spec_id`), title (`invalid_spec_title`) or content (`invalid_spec_content`)", body = ErrorResponse),
        (status = 409, description = "A Spec with this ID exists with a different title or content (`spec_conflict`)", body = ErrorResponse),
    )
)]
async fn put_spec(
    State(state): State<AppState>,
    user: AuthUser,
    Path((project, spec_id)): Path<(String, String)>,
    ApiJson(input): ApiJson<SpecInput>,
) -> Result<(StatusCode, Json<SpecView>), ApiError> {
    let project_id = require_linked_project(&state, &user, &project).await?;
    validate(&spec_id, &input.title, &input.content)?;
    let now = bson::DateTime::now();
    let spec = SpecDoc {
        project_id,
        spec_id,
        title: input.title,
        content: input.content,
        created_by: user.email,
        created_at: now,
        updated_at: now,
    };
    let (stored, created) = store::insert_or_get(&state.db, &spec).await?;
    if created {
        return Ok((StatusCode::CREATED, Json(stored.into())));
    }
    if stored.title != spec.title || stored.content != spec.content {
        return Err(ApiError::SpecConflict(stored.spec_id));
    }
    Ok((StatusCode::OK, Json(stored.into())))
}

/// Returns one Spec of the Project.
#[utoipa::path(
    get,
    path = "/projects/{project}/specs/{spec_id}",
    tag = "specs",
    security(("google_id_token" = [])),
    params(
        ("project" = String, Path, description = "Server-generated Project ID"),
        ("spec_id" = String, Path, description = "Spec ID, e.g. 3fa9c2d1_Spec_004_tax-rounding"),
    ),
    responses(
        (status = 200, description = "The Spec", body = SpecView),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Not linked to the Project (`not_linked`), email not verified or domain not allowed", body = ErrorResponse),
        (status = 404, description = "Unknown Project (`project_not_found`) or Spec (`spec_not_found`)", body = ErrorResponse),
    )
)]
async fn get_spec(
    State(state): State<AppState>,
    user: AuthUser,
    Path((project, spec_id)): Path<(String, String)>,
) -> Result<Json<SpecView>, ApiError> {
    let project_id = require_linked_project(&state, &user, &project).await?;
    let spec = store::find(&state.db, project_id, &spec_id)
        .await?
        .ok_or(ApiError::SpecNotFound)?;
    Ok(Json(spec.into()))
}

/// Lists every Spec of the Project, ordered by Spec ID.
#[utoipa::path(
    get,
    path = "/projects/{project}/specs",
    tag = "specs",
    security(("google_id_token" = [])),
    params(("project" = String, Path, description = "Server-generated Project ID")),
    responses(
        (status = 200, description = "The Project's Specs", body = Vec<SpecView>),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Not linked to the Project (`not_linked`), email not verified or domain not allowed", body = ErrorResponse),
        (status = 404, description = "Unknown Project (`project_not_found`)", body = ErrorResponse),
    )
)]
async fn list_specs(
    State(state): State<AppState>,
    user: AuthUser,
    Path(project): Path<String>,
) -> Result<Json<Vec<SpecView>>, ApiError> {
    let project_id = require_linked_project(&state, &user, &project).await?;
    let specs = store::list_for_project(&state.db, project_id).await?;
    Ok(Json(specs.into_iter().map(SpecView::from).collect()))
}
