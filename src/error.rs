//! The single error type of the API and its JSON rendering:
//! `{"error": {"code": "<stable_snake_case>", "message": "<human text>"}}`.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;

use crate::adrs::Status;
use utoipa::ToSchema;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("no such route")]
    RouteNotFound,
    #[error("an ID token is required: send `Authorization: Bearer <Google ID token>`")]
    MissingToken,
    #[error("the ID token is invalid or not issued for this app")]
    InvalidToken,
    #[error("the ID token has expired: sign in again or refresh it")]
    TokenExpired,
    #[error("the Google account's email address is not verified")]
    EmailNotVerified,
    #[error("the Google account's domain is not allowed")]
    DomainNotAllowed,
    #[error("the Project does not exist")]
    ProjectNotFound,
    #[error("you are not linked to this Project")]
    NotLinked,
    #[error("an ADR cannot be created as {}", status_name(*.0))]
    InvalidInitialStatus(Status),
    #[error("cannot change Status from {} to {}", status_name(*from), status_name(*to))]
    InvalidStatusTransition { from: Status, to: Status },
    #[error("`{0}` cannot be changed once the ADR is no longer Pending")]
    AdrLockedField(&'static str),
    #[error("`superseded_by` is set only by the server")]
    SupersededByNotAllowed,
    #[error("invalid Supersede target: {0}")]
    InvalidSupersedeTarget(String),
    #[error("the request body is invalid: {0}")]
    InvalidBody(String),
    #[error("`since` must be an RFC 3339 timestamp, e.g. 2026-01-01T12:00:00Z: {0}")]
    InvalidSince(String),
    #[error("not a recognizable git remote URL (expected host/owner/repo): {0}")]
    InvalidRemoteUrl(String),
    #[error(
        "not a Spec ID (expected <8 lowercase hex>_Spec_<3+ digits>_<kebab-case name>, at most 200 characters): {0}"
    )]
    InvalidSpecId(String),
    #[error("a Spec title must be 1-500 characters")]
    InvalidSpecTitle,
    #[error("a Spec's content must be 1 byte to 1 MiB")]
    InvalidSpecContent,
    #[error("the Spec does not exist in this Project")]
    SpecNotFound,
    /// An ADR cites a Spec the Project lacks: the request is invalid, so 422 rather than 404.
    #[error("the ADR's `spec` names a Spec this Project does not have: {0}")]
    CitedSpecNotFound(String),
    #[error("a different Spec already has Spec ID `{0}`; Specs are never changed")]
    SpecConflict(String),
    #[error("invalid Concept name: {0}")]
    InvalidConceptName(String),
    #[error("invalid Alias: {0}")]
    InvalidAlias(String),
    #[error("a Concept may have at most {} Aliases", crate::concepts::MAX_ALIASES)]
    TooManyAliases,
    /// The Initial Upload checked the Alias limit, but a concurrent write used it up first.
    #[error(
        "a concurrent write took a Concept to {} Aliases; earlier writes of this request stay",
        crate::concepts::MAX_ALIASES
    )]
    AliasLimitRaced,
    #[error("`{key}` is already a name or Alias of the Concept `{concept}`")]
    AliasTaken { key: String, concept: String },
    #[error("not a Concept or Alias in this Project's Concept Glossary: {}", .0.join(", "))]
    UnknownConcept(Vec<String>),
    #[error("internal error")]
    Internal(String),
}

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Pending => "pending",
        Status::Accepted => "accepted",
        Status::Rejected => "rejected",
        Status::Superseded => "superseded",
    }
}

/// Body of every error response.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorResponse {
    pub error: ErrorDetail,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorDetail {
    /// Stable machine-readable code, e.g. `not_linked`.
    #[schema(example = "not_linked")]
    pub code: String,
    /// Human-readable explanation.
    pub message: String,
    /// Machine-readable specifics, present only for some codes. `alias_taken`:
    /// `{"key": "<normalized name or Alias>", "concept": "<display name of the owning Concept>"}`.
    /// `unknown_concept`: `{"unknown": ["<tag as sent>", ...]}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub details: Option<serde_json::Value>,
}

impl ApiError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::RouteNotFound | Self::ProjectNotFound | Self::SpecNotFound => {
                StatusCode::NOT_FOUND
            }
            Self::MissingToken | Self::InvalidToken | Self::TokenExpired => {
                StatusCode::UNAUTHORIZED
            }
            Self::EmailNotVerified | Self::DomainNotAllowed | Self::NotLinked => {
                StatusCode::FORBIDDEN
            }
            Self::InvalidInitialStatus(_)
            | Self::InvalidStatusTransition { .. }
            | Self::AdrLockedField(_)
            | Self::SupersededByNotAllowed
            | Self::InvalidSupersedeTarget(_)
            | Self::InvalidBody(_)
            | Self::InvalidSince(_)
            | Self::InvalidRemoteUrl(_)
            | Self::InvalidSpecId(_)
            | Self::InvalidSpecTitle
            | Self::InvalidSpecContent
            | Self::CitedSpecNotFound(_)
            | Self::InvalidConceptName(_)
            | Self::InvalidAlias(_)
            | Self::TooManyAliases
            | Self::UnknownConcept(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::SpecConflict(_) | Self::AliasTaken { .. } | Self::AliasLimitRaced => {
                StatusCode::CONFLICT
            }
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::RouteNotFound => "not_found",
            Self::MissingToken => "missing_token",
            Self::InvalidToken => "invalid_token",
            Self::TokenExpired => "token_expired",
            Self::EmailNotVerified => "email_not_verified",
            Self::DomainNotAllowed => "domain_not_allowed",
            Self::ProjectNotFound => "project_not_found",
            Self::NotLinked => "not_linked",
            Self::InvalidInitialStatus(_) => "invalid_initial_status",
            Self::InvalidStatusTransition { .. } => "invalid_status_transition",
            Self::AdrLockedField(_) => "adr_locked_field",
            Self::SupersededByNotAllowed => "superseded_by_not_allowed",
            Self::InvalidSupersedeTarget(_) => "invalid_supersede_target",
            Self::InvalidBody(_) => "invalid_body",
            Self::InvalidSince(_) => "invalid_since",
            Self::InvalidRemoteUrl(_) => "invalid_remote_url",
            Self::InvalidSpecId(_) => "invalid_spec_id",
            Self::InvalidSpecTitle => "invalid_spec_title",
            Self::InvalidSpecContent => "invalid_spec_content",
            Self::SpecNotFound | Self::CitedSpecNotFound(_) => "spec_not_found",
            Self::SpecConflict(_) => "spec_conflict",
            Self::InvalidConceptName(_) => "invalid_concept_name",
            Self::InvalidAlias(_) => "invalid_alias",
            Self::TooManyAliases => "too_many_aliases",
            Self::AliasTaken { .. } => "alias_taken",
            Self::AliasLimitRaced => "alias_limit_raced",
            Self::UnknownConcept(_) => "unknown_concept",
            Self::Internal(_) => "internal_error",
        }
    }
}

impl ApiError {
    /// Machine-readable specifics for the codes that have them.
    pub fn details(&self) -> Option<serde_json::Value> {
        match self {
            Self::AliasTaken { key, concept } => {
                Some(serde_json::json!({ "key": key, "concept": concept }))
            }
            Self::UnknownConcept(unknown) => Some(serde_json::json!({ "unknown": unknown })),
            _ => None,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        if let Self::Internal(detail) = &self {
            // The detail is for operators only; clients get a generic message.
            tracing::error!(%detail, "internal error");
        }
        let body = ErrorResponse {
            error: ErrorDetail {
                code: self.code().to_owned(),
                message: self.to_string(),
                details: self.details(),
            },
        };
        (self.status(), Json(body)).into_response()
    }
}

impl From<mongodb::error::Error> for ApiError {
    fn from(err: mongodb::error::Error) -> Self {
        Self::Internal(err.to_string())
    }
}

impl From<axum::extract::rejection::JsonRejection> for ApiError {
    fn from(rejection: axum::extract::rejection::JsonRejection) -> Self {
        Self::InvalidBody(rejection.body_text())
    }
}

/// Fallback handler: unknown routes get the standard JSON error.
pub async fn route_not_found() -> ApiError {
    ApiError::RouteNotFound
}
