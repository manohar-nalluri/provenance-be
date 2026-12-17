//! Projects and the Links between Users and Projects.

use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::AuthUser,
    error::{ApiError, ErrorResponse},
    state::AppState,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(list_projects))
}

/// A Project as the Mac app sees it.
#[derive(Debug, Serialize, ToSchema)]
pub struct ProjectView {
    /// Server-generated Project ID; use it in paths.
    pub id: String,
    /// Normalized Project Identifier, `host/owner/repo`.
    pub identifier: String,
}

/// Lists the Projects the caller has a Link to.
#[utoipa::path(
    get,
    path = "/projects",
    tag = "projects",
    security(("google_id_token" = [])),
    responses(
        (status = 200, description = "The caller's linked Projects", body = Vec<ProjectView>),
        (status = 401, description = "Missing or invalid ID token", body = ErrorResponse),
        (status = 403, description = "Email not verified or domain not allowed", body = ErrorResponse),
    )
)]
async fn list_projects(_user: AuthUser) -> Result<Json<Vec<ProjectView>>, ApiError> {
    Ok(Json(Vec::new()))
}
