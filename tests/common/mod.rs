//! Test harness: the full axum app in-process against a uniquely named MongoDB database
//! per test, dropped afterwards. The only seam is the HTTP API.

#![allow(dead_code)] // each test binary uses a different subset of the helpers

use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use provenance_be::{app, auth::KeySource, config::Config, db, state::AppState};
use serde_json::Value;
use tower::ServiceExt;

pub const MONGO_URI: &str = "mongodb://localhost:27017/?replicaSet=rs0&directConnection=true";

/// Configuration built in code, so tests never need a `.env` file.
pub fn test_config(db_name: &str) -> Config {
    Config {
        mongo_uri: std::env::var("TEST_MONGO_URI").unwrap_or_else(|_| MONGO_URI.to_owned()),
        mongo_db: db_name.to_owned(),
        google_client_id: "test-client-id.apps.googleusercontent.com".to_owned(),
        allowed_domains: vec!["example.com".to_owned()],
        port: 0,
        enable_docs: true,
        key_source: KeySource::StaticRsaPem {
            kid: TEST_KID.to_owned(),
            public_pem: include_str!("keys/test_public.pem").to_owned(),
        },
    }
}

pub const TEST_KID: &str = "test-key";
pub const TEST_CLIENT_ID: &str = "test-client-id.apps.googleusercontent.com";

/// Claims of a test ID token; defaults describe a valid token for an allowed User.
pub struct TokenSpec {
    pub email: String,
    pub email_verified: bool,
    pub hd: Option<String>,
    pub aud: String,
    pub iss: String,
    /// Seconds from now until expiry (negative = already expired).
    pub expires_in: i64,
    /// Sign with a key the server does not trust.
    pub sign_with_untrusted_key: bool,
}

impl TokenSpec {
    pub fn user(email: &str) -> Self {
        Self {
            email: email.to_owned(),
            email_verified: true,
            hd: email.split_once('@').map(|(_, d)| d.to_owned()),
            aud: TEST_CLIENT_ID.to_owned(),
            iss: "https://accounts.google.com".to_owned(),
            expires_in: 3600,
            sign_with_untrusted_key: false,
        }
    }

    pub fn sign(&self) -> String {
        let now = chrono::Utc::now().timestamp();
        let mut claims = serde_json::json!({
            "iss": self.iss,
            "aud": self.aud,
            "sub": "1234567890",
            "email": self.email,
            "email_verified": self.email_verified,
            "iat": now,
            "exp": now + self.expires_in,
        });
        if let Some(hd) = &self.hd {
            claims["hd"] = Value::String(hd.clone());
        }
        let pem = if self.sign_with_untrusted_key {
            include_str!("keys/other_private.pem")
        } else {
            include_str!("keys/test_private.pem")
        };
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some(TEST_KID.to_owned());
        jsonwebtoken::encode(
            &header,
            &claims,
            &EncodingKey::from_rsa_pem(pem.as_bytes()).expect("test key"),
        )
        .expect("sign test token")
    }
}

/// A valid ID token for `email` (the domain after `@` is the `hd` claim).
pub fn token_for(email: &str) -> String {
    TokenSpec::user(email).sign()
}

pub struct TestApp {
    router: Router,
    config: Arc<Config>,
}

impl TestApp {
    pub async fn spawn() -> Self {
        Self::spawn_with(|_| {}).await
    }

    /// Spawns the app after letting the test adjust the configuration.
    pub async fn spawn_with(tweak: impl FnOnce(&mut Config)) -> Self {
        let db_name = format!("test_{}", uuid::Uuid::new_v4().simple());
        let mut config = test_config(&db_name);
        tweak(&mut config);
        let database = db::connect(&config.mongo_uri, &config.mongo_db)
            .await
            .expect("connect to test MongoDB (is `docker compose up -d` running?)");
        db::ensure_indexes(&database).await.expect("create indexes");
        let state = AppState::new(database, config);
        let config = Arc::clone(&state.config);
        let router = app::build(state);
        Self { router, config }
    }

    /// Number of Users stored. Reads MongoDB directly because no endpoint exposes Users;
    /// the only test that needs it is "first request creates the User".
    pub async fn user_count(&self, email: &str) -> u64 {
        let database = db::connect(&self.config.mongo_uri, &self.config.mongo_db)
            .await
            .expect("connect");
        database
            .collection::<mongodb::bson::Document>("users")
            .count_documents(mongodb::bson::doc! { "email": email })
            .await
            .expect("count users")
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Sends one request and returns the status and the JSON body (`Null` when empty or not JSON).
    pub async fn request(
        &self,
        method: Method,
        path: &str,
        bearer: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let (status, bytes) = self.request_raw(method, path, bearer, body).await;
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    pub async fn request_raw(
        &self,
        method: Method,
        path: &str,
        bearer: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Vec<u8>) {
        let mut builder = Request::builder().method(method).uri(path);
        if let Some(token) = bearer {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let request = match body {
            Some(json) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json.to_string())),
            None => builder.body(Body::empty()),
        }
        .expect("build request");
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("router is infallible");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("read body")
            .to_bytes();
        (status, bytes.to_vec())
    }

    pub async fn get(&self, path: &str, bearer: Option<&str>) -> (StatusCode, Value) {
        self.request(Method::GET, path, bearer, None).await
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        // Drop the per-test database on a separate thread with its own runtime,
        // because `Drop` is synchronous and the test runtime may be single-threaded.
        let uri = self.config.mongo_uri.clone();
        let name = self.config.mongo_db.clone();
        let _ = std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async {
                if let Ok(database) = db::connect(&uri, &name).await {
                    let _ = database.drop().await;
                }
            });
        })
        .join();
    }
}
