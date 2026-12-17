//! Runtime configuration, read from environment variables (`.env` in development).

use std::fmt;

use crate::auth::KeySource;

/// Everything the server needs to start. Built from the environment in production
/// and constructed directly in tests, so tests never need a `.env` file.
#[derive(Debug, Clone)]
pub struct Config {
    pub mongo_uri: String,
    pub mongo_db: String,
    pub google_client_id: String,
    /// Google Workspace domains allowed to sign in (compared to the token's `hd` claim).
    pub allowed_domains: Vec<String>,
    pub port: u16,
    /// Serve Swagger UI at `/docs` and the spec at `/openapi.json`.
    pub enable_docs: bool,
    /// Where ID-token verification keys come from; Google in production, a fixed key in tests.
    pub key_source: KeySource,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("missing required environment variable {0}")]
    Missing(&'static str),
    #[error("invalid value for environment variable {name}: {reason}")]
    Invalid { name: &'static str, reason: String },
}

impl Config {
    /// Reads the configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads the configuration through `lookup`, so the parsing is independent of the process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let required = |name: &'static str| {
            lookup(name)
                .filter(|v| !v.trim().is_empty())
                .ok_or(ConfigError::Missing(name))
        };

        let allowed_domains: Vec<String> = required("ALLOWED_DOMAINS")?
            .split(',')
            .map(|d| d.trim().to_lowercase())
            .filter(|d| !d.is_empty())
            .collect();
        if allowed_domains.is_empty() {
            return Err(ConfigError::Invalid {
                name: "ALLOWED_DOMAINS",
                reason: "must list at least one domain".into(),
            });
        }

        let port =
            match lookup("PORT") {
                Some(raw) => raw.trim().parse().map_err(|e: std::num::ParseIntError| {
                    ConfigError::Invalid {
                        name: "PORT",
                        reason: e.to_string(),
                    }
                })?,
                None => 8080,
            };

        let enable_docs = match lookup("ENABLE_DOCS") {
            Some(raw) => parse_bool(&raw).ok_or_else(|| ConfigError::Invalid {
                name: "ENABLE_DOCS",
                reason: format!("expected true or false, got {raw:?}"),
            })?,
            None => true,
        };

        Ok(Self {
            mongo_uri: required("MONGO_URI")?,
            mongo_db: required("MONGO_DB")?,
            google_client_id: required("GOOGLE_CLIENT_ID")?,
            allowed_domains,
            port,
            enable_docs,
            key_source: KeySource::google(),
        })
    }
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

impl fmt::Display for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "port={} db={} domains={:?} docs={}",
            self.port, self.mongo_db, self.allowed_domains, self.enable_docs
        )
    }
}
