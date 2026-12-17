//! Google ID-token authentication.
//!
//! Interface: [`require_auth`] turns a `Bearer` token into an [`AuthUser`] request
//! extension or a 401/403 error. Key fetching, caching and claim checks stay inside.
//! Handlers that need the caller take an [`AuthUser`] argument.

mod keys;

use axum::{
    Extension,
    extract::{FromRequestParts, Request},
    http::{header, request::Parts},
    middleware::Next,
    response::Response,
};
use jsonwebtoken::{Algorithm, Validation, decode, decode_header, errors::ErrorKind};
pub use keys::{KeyError, KeySource, KeyStore};
use serde::Deserialize;

use crate::{error::ApiError, state::AppState, users};

const ISSUERS: [&str; 2] = ["accounts.google.com", "https://accounts.google.com"];

/// The authenticated User, identified by their (lowercased) email address.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub email: String,
}

#[derive(Debug, Deserialize)]
struct Claims {
    email: String,
    #[serde(default)]
    email_verified: bool,
    hd: Option<String>,
}

impl<S: Send + Sync> FromRequestParts<S> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, ApiError> {
        // Present whenever the route sits behind `require_auth`.
        parts
            .extensions
            .get::<AuthUser>()
            .cloned()
            .ok_or(ApiError::MissingToken)
    }
}

/// Middleware (needs the `AppState` extension, added in `app::build`): verifies the ID token, upserts the User, and stores an [`AuthUser`] on the request.
pub async fn require_auth(
    Extension(state): Extension<AppState>,
    mut req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let token = bearer_token(&req)?;
    let user = authenticate(&state, token).await?;
    users::ensure_exists(&state.db, &user.email).await?;
    req.extensions_mut().insert(user);
    Ok(next.run(req).await)
}

fn bearer_token(req: &Request) -> Result<&str, ApiError> {
    let value = req
        .headers()
        .get(header::AUTHORIZATION)
        .ok_or(ApiError::MissingToken)?
        .to_str()
        .map_err(|_| ApiError::InvalidToken)?;
    value
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or(ApiError::InvalidToken)
}

async fn authenticate(state: &AppState, token: &str) -> Result<AuthUser, ApiError> {
    let header = decode_header(token).map_err(|_| ApiError::InvalidToken)?;
    if header.alg != Algorithm::RS256 {
        return Err(ApiError::InvalidToken);
    }
    let kid = header.kid.ok_or(ApiError::InvalidToken)?;
    let key = state
        .keys
        .decoding_key(&kid)
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .ok_or(ApiError::InvalidToken)?;

    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[&state.config.google_client_id]);
    validation.set_issuer(&ISSUERS);
    validation.set_required_spec_claims(&["exp", "iss", "aud"]);
    let claims = decode::<Claims>(token, &key, &validation)
        .map_err(|e| {
            tracing::debug!(reason = %e, "rejected ID token");
            match e.kind() {
                ErrorKind::ExpiredSignature => ApiError::TokenExpired,
                _ => ApiError::InvalidToken,
            }
        })?
        .claims;

    if !claims.email_verified {
        return Err(ApiError::EmailNotVerified);
    }
    let domain_allowed = claims.hd.as_deref().is_some_and(|hd| {
        state
            .config
            .allowed_domains
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(hd))
    });
    if !domain_allowed {
        return Err(ApiError::DomainNotAllowed);
    }

    Ok(AuthUser {
        email: claims.email.to_lowercase(),
    })
}
