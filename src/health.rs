//! `GET /health`: unauthenticated liveness plus MongoDB reachability.

use std::time::Duration;

use axum::{Json, extract::State, http::StatusCode};
use mongodb::bson::doc;
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::state::AppState;

const PING_TIMEOUT: Duration = Duration::from_secs(2);

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(health))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    /// `ok` when everything is reachable, `degraded` otherwise.
    #[schema(example = "ok")]
    pub status: &'static str,
    /// Whether MongoDB answered a ping.
    pub mongo: bool,
}

/// Reports that the server is up and whether MongoDB is reachable.
#[utoipa::path(
    get,
    path = "/health",
    tag = "health",
    responses(
        (status = 200, description = "Server and MongoDB are up", body = HealthResponse),
        (status = 503, description = "MongoDB is unreachable", body = HealthResponse),
    )
)]
async fn health(State(state): State<AppState>) -> (StatusCode, Json<HealthResponse>) {
    let ping = state.db.run_command(doc! { "ping": 1 });
    let mongo = matches!(tokio::time::timeout(PING_TIMEOUT, ping).await, Ok(Ok(_)));
    if mongo {
        (
            StatusCode::OK,
            Json(HealthResponse {
                status: "ok",
                mongo,
            }),
        )
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(HealthResponse {
                status: "degraded",
                mongo,
            }),
        )
    }
}
