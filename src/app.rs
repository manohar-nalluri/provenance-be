//! Assembles the full axum application.
//!
//! Each feature module exposes `routes() -> OpenApiRouter<AppState>`; they are merged
//! here, in one place. A route registered through `OpenApiRouter` cannot exist without
//! appearing in the OpenAPI document.

use std::time::Duration;

use axum::{Extension, Router, http::Request, http::StatusCode, middleware};
use tower_http::{
    compression::CompressionLayer,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    timeout::TimeoutLayer,
    trace::TraceLayer,
};
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;

use crate::{
    adrs, auth, bulk, concepts, error::route_not_found, health, openapi::ApiDoc, projects, specs,
    state::AppState, sync,
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Every route plus the OpenAPI document that describes them.
fn api_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::with_openapi(ApiDoc::openapi())
        .merge(public_routes())
        .merge(protected_routes())
}

/// Routes that need no sign-in. Everything else must go through `protected_routes`.
fn public_routes() -> OpenApiRouter<AppState> {
    health::routes()
}

/// Routes behind the Google ID-token middleware: add new feature routers here.
fn protected_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .merge(projects::routes())
        .merge(adrs::routes())
        .merge(specs::routes())
        .merge(concepts::routes())
        .merge(bulk::routes())
        .merge(sync::routes())
        .route_layer(middleware::from_fn(auth::require_auth))
}

/// The OpenAPI document, generated from the code (used by the snapshot test and `gen-openapi`).
pub fn openapi() -> utoipa::openapi::OpenApi {
    api_router().split_for_parts().1
}

/// Builds the full application with all middleware, ready to serve.
pub fn build(state: AppState) -> Router {
    let (router, api) = api_router().split_for_parts();
    let mut router = router.fallback(route_not_found);

    if state.config.enable_docs {
        router = router.merge(SwaggerUi::new("/docs").url("/openapi.json", api));
    }

    router
        .layer(CompressionLayer::new())
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            REQUEST_TIMEOUT,
        ))
        .layer(
            TraceLayer::new_for_http().make_span_with(|req: &Request<_>| {
                let request_id = req
                    .headers()
                    .get("x-request-id")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("-");
                tracing::info_span!(
                    "request",
                    %request_id,
                    method = %req.method(),
                    path = %req.uri().path(),
                )
            }),
        )
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
        .layer(Extension(state.clone()))
        .with_state(state)
}
