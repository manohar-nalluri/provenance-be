//! Projects and the Links between Users and Projects.
//!
//! Project IDs in paths are always the server-generated ID (hex), never the Project
//! Identifier, which contains slashes.

mod identifier;
mod store;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

pub use store::{ensure_indexes, ensure_link, find_or_create_project, linked_project_ids};

use crate::{
    adrs::{self, AdrView},
    auth::AuthUser,
    concepts::{self, ConceptView},
    error::{ApiError, ErrorResponse},
    extract::ApiJson,
    specs::{self, SpecView},
    state::AppState,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_projects))
        .routes(routes!(link_project))
        .routes(routes!(unlink_project))
}

/// A Project as the Mac app sees it.
#[derive(Debug, Serialize, ToSchema)]
pub struct ProjectView {
    /// Server-generated Project ID; use it in paths.
    #[schema(example = "665f1c2e9b1e8a3d4c5b6a79")]
    pub id: String,
    /// Normalized Project Identifier, `host/owner/repo`.
    #[schema(example = "github.com/acme/widgets")]
    pub identifier: String,
}

impl From<store::ProjectDoc> for ProjectView {
    fn from(p: store::ProjectDoc) -> Self {
        Self {
            id: p.id.to_hex(),
            identifier: p.identifier,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LinkRequest {
    /// The upstream git remote URL (SSH, HTTPS, with or without `.git`).
    #[schema(example = "git@github.com:Acme/Widgets.git")]
    pub remote_url: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LinkResponse {
    pub project: ProjectView,
    /// All of the Project's current ADRs (a `since` timestamp would skip the ones that predate this Link).
    pub adrs: Vec<AdrView>,
    /// All of the Project's Specs, ordered by Spec ID.
    pub specs: Vec<SpecView>,
    /// The Project's whole Concept Glossary, ordered by normalized name.
    pub concepts: Vec<ConceptView>,
}

/// Checks that `project` is an existing Project the caller is linked to.
/// Unknown Project: 404 `project_not_found`; not linked: 403 `not_linked`.
pub async fn require_linked_project(
    state: &AppState,
    user: &AuthUser,
    project: &str,
) -> Result<ObjectId, ApiError> {
    let id = ObjectId::parse_str(project).map_err(|_| ApiError::ProjectNotFound)?;
    if !store::project_exists(&state.db, id).await? {
        return Err(ApiError::ProjectNotFound);
    }
    if !store::is_linked(&state.db, &user.email, id).await? {
        return Err(ApiError::NotLinked);
    }
    Ok(id)
}

/// Lists the Projects the caller has a Link to.
#[utoipa::path(
    get,
    path = "/projects",
    tag = "projects",
    security(("google_id_token" = [])),
    responses(
        (status = 200, description = "The caller's linked Projects", body = Vec<ProjectView>),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Email not verified or domain not allowed", body = ErrorResponse),
    )
)]
async fn list_projects(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<ProjectView>>, ApiError> {
    let ids = store::linked_project_ids(&state.db, &user.email).await?;
    let projects = store::projects_by_ids(&state.db, &ids).await?;
    Ok(Json(projects.into_iter().map(ProjectView::from).collect()))
}

/// Links the caller to the Project with this git remote URL, creating the Project if needed.
///
/// Any form of the same remote URL resolves to one Project. Linking again is a no-op.
/// Returns all of the Project's ADRs, Specs and Concepts, so a newly linked Project is complete
/// without waiting for a Sync.
#[utoipa::path(
    post,
    path = "/projects/link",
    tag = "projects",
    security(("google_id_token" = [])),
    request_body = LinkRequest,
    responses(
        (status = 200, description = "The linked Project with all its ADRs, Specs and Concepts", body = LinkResponse),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Email not verified or domain not allowed", body = ErrorResponse),
        (status = 422, description = "Invalid body or unrecognizable remote URL", body = ErrorResponse),
    )
)]
async fn link_project(
    State(state): State<AppState>,
    user: AuthUser,
    ApiJson(body): ApiJson<LinkRequest>,
) -> Result<Json<LinkResponse>, ApiError> {
    let identifier = identifier::normalize(&body.remote_url)?;
    let project = store::find_or_create_project(&state.db, &identifier).await?;
    store::ensure_link(&state.db, &user.email, project.id).await?;
    let adrs = adrs::list_for_project(&state.db, project.id).await?;
    let specs = specs::list_for_project(&state.db, project.id).await?;
    let concepts = concepts::list_for_project(&state.db, project.id).await?;
    Ok(Json(LinkResponse {
        project: project.into(),
        adrs: adrs.into_iter().map(AdrView::from).collect(),
        specs: specs.into_iter().map(SpecView::from).collect(),
        concepts: concepts.into_iter().map(ConceptView::from).collect(),
    }))
}

/// Removes the caller's Link to a Project. Idempotent; ADRs already downloaded stay on the Mac.
#[utoipa::path(
    delete,
    path = "/projects/{project}/link",
    tag = "projects",
    security(("google_id_token" = [])),
    params(("project" = String, Path, description = "Server-generated Project ID")),
    responses(
        (status = 204, description = "The caller is no longer linked to the Project"),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Email not verified or domain not allowed", body = ErrorResponse),
    )
)]
async fn unlink_project(
    State(state): State<AppState>,
    user: AuthUser,
    Path(project): Path<String>,
) -> Result<StatusCode, ApiError> {
    // An unparsable ID cannot match any Link, so there is nothing to remove.
    if let Ok(id) = ObjectId::parse_str(&project) {
        store::remove_link(&state.db, &user.email, id).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
