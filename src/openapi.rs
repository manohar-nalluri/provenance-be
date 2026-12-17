//! OpenAPI document metadata shared by every route.
//!
//! Regenerate the committed `openapi.json` with one command:
//! `cargo run --bin gen-openapi`

use utoipa::{
    Modify, OpenApi,
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
};

use crate::error::{ErrorDetail, ErrorResponse};

/// Name of the Bearer security scheme; reference it from protected handlers with
/// `security(("google_id_token" = []))`.
pub const GOOGLE_ID_TOKEN: &str = "google_id_token";

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Provenance API",
        description = "Stores and syncs the ADRs that teams record, per Project."
    ),
    components(schemas(ErrorResponse, ErrorDetail)),
    modifiers(&SecurityAddon)
)]
pub struct ApiDoc;

struct SecurityAddon;

impl Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            GOOGLE_ID_TOKEN,
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .bearer_format("JWT")
                    .description(Some("Google ID token of the signed-in User"))
                    .build(),
            ),
        );
    }
}
