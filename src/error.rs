//! The single error type of the API and its JSON rendering:
//! `{"error": {"code": "<stable_snake_case>", "message": "<human text>"}}`.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("no such route")]
    RouteNotFound,
    #[error("an ID token is required: send `Authorization: Bearer <Google ID token>`")]
    MissingToken,
    #[error("the ID token is invalid, expired, or not issued for this app")]
    InvalidToken,
    #[error("the Google account's email address is not verified")]
    EmailNotVerified,
    #[error("the Google account's domain is not allowed")]
    DomainNotAllowed,
    #[error("the Project does not exist")]
    ProjectNotFound,
    #[error("you are not linked to this Project")]
    NotLinked,
    #[error("the request body is invalid: {0}")]
    InvalidBody(String),
    #[error("not a recognizable git remote URL (expected host/owner/repo): {0}")]
    InvalidRemoteUrl(String),
    #[error("internal error")]
    Internal(String),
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
}

impl ApiError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::RouteNotFound | Self::ProjectNotFound => StatusCode::NOT_FOUND,
            Self::MissingToken | Self::InvalidToken => StatusCode::UNAUTHORIZED,
            Self::EmailNotVerified | Self::DomainNotAllowed | Self::NotLinked => {
                StatusCode::FORBIDDEN
            }
            Self::InvalidBody(_) | Self::InvalidRemoteUrl(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::RouteNotFound => "not_found",
            Self::MissingToken => "missing_token",
            Self::InvalidToken => "invalid_token",
            Self::EmailNotVerified => "email_not_verified",
            Self::DomainNotAllowed => "domain_not_allowed",
            Self::ProjectNotFound => "project_not_found",
            Self::NotLinked => "not_linked",
            Self::InvalidBody(_) => "invalid_body",
            Self::InvalidRemoteUrl(_) => "invalid_remote_url",
            Self::Internal(_) => "internal_error",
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
