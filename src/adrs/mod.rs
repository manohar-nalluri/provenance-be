//! ADRs: single create/update today; Supersede, Initial Upload and Sync extend it.
//!
//! Layout, so several people can add to it with minimal conflicts:
//! - `model`: stored form (`AdrDoc`) and API view (`AdrView`), shared by every ADR endpoint.
//! - `store`: MongoDB access.
//! - `citations`: the Spec and Concepts an ADR cites, checked against the Project.
//! - `rules`: pure write rules of the single upsert (ticket 05 extends them with Supersede checks).
//! - `upsert`: `PUT /projects/{project}/adrs/{adr_id}` (ticket 05 adds the Supersede transaction).
//! - A bulk handler (ticket 06) goes in its own `bulk.rs`: add `mod bulk;` and merge `bulk::routes()` below.
//! - Sync (ticket 07) lives in its own top-level `sync` module and is merged in `app.rs`.

mod bulk;
mod citations;
mod model;
mod rules;
mod store;
mod upsert;

pub use model::{AdrDoc, AdrView, Status};
pub use store::{ADRS, ensure_indexes, list_for_project};

use utoipa_axum::router::OpenApiRouter;

use crate::state::AppState;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .merge(upsert::routes())
        .merge(bulk::routes())
}
