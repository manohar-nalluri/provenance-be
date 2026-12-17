//! Specs: uploaded once by the Mac app, never changed, read by every linked User.
//!
//! - `model`: stored form (`SpecDoc`) and API view (`SpecView`).
//! - `store`: MongoDB access.
//! - `spec_id`: the Spec ID format check, shared with ADR validation.
//! - `handlers`: `PUT`/`GET` endpoints.

mod handlers;
mod model;
mod spec_id;
mod store;

pub use handlers::validate;
pub use model::{SpecDoc, SpecView};
pub use spec_id::is_valid_spec_id;
pub use store::{SPECS, ensure_indexes, find, list_for_project, overwrite};

use utoipa_axum::router::OpenApiRouter;

use crate::state::AppState;

pub fn routes() -> OpenApiRouter<AppState> {
    handlers::routes()
}
