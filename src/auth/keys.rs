//! Where Google's public signing keys come from, and an in-memory cache of them.

use std::time::{Duration, Instant};

use jsonwebtoken::{
    DecodingKey,
    jwk::{Jwk, JwkSet},
};
use tokio::sync::RwLock;

pub const GOOGLE_CERTS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";

/// Minimum gap between refetches triggered by an unknown key ID, so a stream of
/// forged tokens cannot make the server hammer Google.
const MIN_REFRESH_INTERVAL: Duration = Duration::from_secs(10);
const DEFAULT_TTL: Duration = Duration::from_secs(3600);

/// Source of the public keys that ID tokens are verified against.
#[derive(Debug, Clone)]
pub enum KeySource {
    /// Google's published JWK set (production).
    Google { certs_url: String },
    /// A fixed RSA public key (PEM), for tests that sign their own tokens.
    StaticRsaPem { kid: String, public_pem: String },
}

impl KeySource {
    pub fn google() -> Self {
        Self::Google {
            certs_url: GOOGLE_CERTS_URL.to_owned(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error("cannot fetch signing keys: {0}")]
    Fetch(String),
    #[error("invalid signing key: {0}")]
    Invalid(String),
}

struct Cached {
    keys: JwkSet,
    fetched_at: Instant,
    ttl: Duration,
}

pub struct KeyStore {
    source: KeySource,
    http: reqwest::Client,
    cache: RwLock<Option<Cached>>,
}

impl KeyStore {
    pub fn new(source: KeySource) -> Self {
        Self {
            source,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap_or_default(),
            cache: RwLock::new(None),
        }
    }

    /// Returns the key with the given `kid`, refreshing the cache when it is
    /// expired or the key ID is unknown.
    pub async fn decoding_key(&self, kid: &str) -> Result<Option<DecodingKey>, KeyError> {
        if let KeySource::StaticRsaPem {
            kid: static_kid,
            public_pem,
        } = &self.source
        {
            if static_kid != kid {
                return Ok(None);
            }
            return DecodingKey::from_rsa_pem(public_pem.as_bytes())
                .map(Some)
                .map_err(|e| KeyError::Invalid(e.to_string()));
        }

        if let Some(key) = self.cached(kid, false).await? {
            return Ok(Some(key));
        }
        self.refresh().await?;
        self.cached(kid, true).await
    }

    /// Looks `kid` up in the cache. Unless `ignore_expiry`, an expired cache counts as a miss.
    async fn cached(
        &self,
        kid: &str,
        ignore_expiry: bool,
    ) -> Result<Option<DecodingKey>, KeyError> {
        let guard = self.cache.read().await;
        let Some(cached) = guard.as_ref() else {
            return Ok(None);
        };
        if !ignore_expiry && cached.fetched_at.elapsed() > cached.ttl {
            return Ok(None);
        }
        cached.keys.find(kid).map(decoding_key_from_jwk).transpose()
    }

    async fn refresh(&self) -> Result<(), KeyError> {
        let KeySource::Google { certs_url } = &self.source else {
            return Ok(());
        };
        if let Some(cached) = self.cache.read().await.as_ref()
            && cached.fetched_at.elapsed() < MIN_REFRESH_INTERVAL
        {
            return Ok(());
        }

        let response = self
            .http
            .get(certs_url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| KeyError::Fetch(e.to_string()))?;
        let ttl = response
            .headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .and_then(max_age)
            .unwrap_or(DEFAULT_TTL);
        let keys: JwkSet = response
            .json()
            .await
            .map_err(|e| KeyError::Fetch(e.to_string()))?;

        *self.cache.write().await = Some(Cached {
            keys,
            fetched_at: Instant::now(),
            ttl,
        });
        Ok(())
    }
}

fn decoding_key_from_jwk(jwk: &Jwk) -> Result<DecodingKey, KeyError> {
    DecodingKey::from_jwk(jwk).map_err(|e| KeyError::Invalid(e.to_string()))
}

/// Extracts `max-age=<seconds>` from a `Cache-Control` header value.
fn max_age(header: &str) -> Option<Duration> {
    header
        .split(',')
        .filter_map(|d| d.trim().strip_prefix("max-age="))
        .find_map(|secs| secs.parse().ok())
        .map(Duration::from_secs)
}
