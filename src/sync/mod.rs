//! `GET /sync`: every ADR, Spec and Concept that changed since the previous Sync, across the
//! caller's linked Projects.

use axum::{
    Json,
    extract::{Query, State},
};
use chrono::{DateTime, Duration, Utc};
use futures_util::TryStreamExt;
use mongodb::bson::{self, doc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    adrs::{AdrDoc, AdrView},
    auth::AuthUser,
    concepts::{self, ConceptDoc, ConceptView},
    error::{ApiError, ErrorResponse},
    projects,
    specs::{self, SpecDoc, SpecView},
    state::AppState,
};

/// Syncs reach this far back before `since`, so a record written while the previous Sync
/// was running is never missed. Duplicates are harmless: the Mac app upserts by ID
/// (ADR ID, Spec ID, Concept name).
const SYNC_OVERLAP: Duration = Duration::seconds(5);

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(sync))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct SyncParams {
    /// `synced_at` from the previous Sync (RFC 3339, UTC). Omit for a full download.
    #[param(example = "2026-01-01T12:00:00Z")]
    since: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SyncResponse {
    /// ADRs changed since `since` (minus a few seconds of overlap), across all linked Projects.
    adrs: Vec<AdrView>,
    /// Specs created since `since` (minus the same overlap), across all linked Projects.
    specs: Vec<SpecView>,
    /// Concepts created or given new Aliases since `since` (minus the same overlap), across all
    /// linked Projects.
    concepts: Vec<ConceptView>,
    /// Server UTC time when this Sync's query started; send it as the next `since`.
    synced_at: DateTime<Utc>,
}

/// Returns every ADR, Spec and Concept in the caller's linked Projects changed since the
/// previous Sync.
///
/// Without `since`, returns everything. The window starts a few seconds before `since`, so the
/// same record may be returned by consecutive Syncs; upsert ADRs by ADR ID, Specs by Spec ID and
/// Concepts by normalized name. A Concept comes back when it gains an Alias.
#[utoipa::path(
    get,
    path = "/sync",
    tag = "sync",
    security(("google_id_token" = [])),
    params(SyncParams),
    responses(
        (status = 200, description = "Changed ADRs, Specs and Concepts and the new `synced_at`", body = SyncResponse),
        (status = 401, description = "Missing, invalid or expired ID token (`missing_token`, `invalid_token`, `token_expired`)", body = ErrorResponse),
        (status = 403, description = "Email not verified or domain not allowed", body = ErrorResponse),
        (status = 422, description = "`since` is not an RFC 3339 timestamp (`invalid_since`)", body = ErrorResponse),
    )
)]
async fn sync(
    State(state): State<AppState>,
    user: AuthUser,
    Query(params): Query<SyncParams>,
) -> Result<Json<SyncResponse>, ApiError> {
    // Captured before querying so a write landing mid-query is covered by the next overlap.
    let synced_at = Utc::now();
    let since = params
        .since
        .as_deref()
        .map(|raw| {
            DateTime::parse_from_rfc3339(raw)
                .map(|t| t.with_timezone(&Utc))
                .map_err(|_| ApiError::InvalidSince(raw.to_owned()))
        })
        .transpose()?;

    let project_ids = projects::linked_project_ids(&state.db, &user.email).await?;
    let mut filter = doc! { "project_id": { "$in": project_ids } };
    if let Some(since) = since {
        let from = bson::DateTime::from_millis((since - SYNC_OVERLAP).timestamp_millis());
        filter.insert("updated_at", doc! { "$gt": from });
    }

    let adrs: Vec<AdrDoc> = state
        .db
        .collection::<AdrDoc>(crate::adrs::ADRS)
        .find(filter.clone())
        .sort(doc! { "project_id": 1, "adr_id": 1 })
        .await?
        .try_collect()
        .await?;
    let specs: Vec<SpecDoc> = state
        .db
        .collection::<SpecDoc>(specs::SPECS)
        .find(filter.clone())
        .sort(doc! { "project_id": 1, "spec_id": 1 })
        .await?
        .try_collect()
        .await?;
    let mut concepts: Vec<ConceptDoc> = state
        .db
        .collection::<ConceptDoc>(concepts::CONCEPTS)
        .find(filter)
        .await?
        .try_collect()
        .await?;
    // keys[0] is the normalized name; Mongo would sort an array field by its smallest element.
    concepts.sort_by(|a, b| (a.project_id, &a.keys[0]).cmp(&(b.project_id, &b.keys[0])));

    Ok(Json(SyncResponse {
        adrs: adrs.into_iter().map(AdrView::from).collect(),
        specs: specs.into_iter().map(SpecView::from).collect(),
        concepts: concepts.into_iter().map(ConceptView::from).collect(),
        synced_at,
    }))
}
