mod common;

use axum::http::StatusCode;
use common::{TestApp, TokenSpec, token_for};

async fn get_projects(app: &TestApp, token: Option<&str>) -> (StatusCode, serde_json::Value) {
    app.get("/projects", token).await
}

#[tokio::test]
async fn valid_token_should_be_accepted() {
    let app = TestApp::spawn().await;

    let (status, body) = get_projects(&app, Some(&token_for("sam@example.com"))).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, serde_json::json!([]));
}

#[tokio::test]
async fn missing_token_should_return_401() {
    let app = TestApp::spawn().await;

    let (status, body) = get_projects(&app, None).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "missing_token");
}

#[tokio::test]
async fn garbage_token_should_return_401() {
    let app = TestApp::spawn().await;

    let (status, body) = get_projects(&app, Some("not-a-jwt")).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "invalid_token");
}

#[tokio::test]
async fn expired_token_should_return_401() {
    let app = TestApp::spawn().await;
    let mut spec = TokenSpec::user("sam@example.com");
    spec.expires_in = -3600;

    let (status, body) = get_projects(&app, Some(&spec.sign())).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "token_expired");
}

#[tokio::test]
async fn wrong_audience_should_return_401() {
    let app = TestApp::spawn().await;
    let mut spec = TokenSpec::user("sam@example.com");
    spec.aud = "someone-elses-app".to_owned();

    let (status, _) = get_projects(&app, Some(&spec.sign())).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn wrong_issuer_should_return_401() {
    let app = TestApp::spawn().await;
    let mut spec = TokenSpec::user("sam@example.com");
    spec.iss = "https://evil.example".to_owned();

    let (status, _) = get_projects(&app, Some(&spec.sign())).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn bare_accounts_google_com_issuer_should_be_accepted() {
    let app = TestApp::spawn().await;
    let mut spec = TokenSpec::user("sam@example.com");
    spec.iss = "accounts.google.com".to_owned();

    let (status, _) = get_projects(&app, Some(&spec.sign())).await;

    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn badly_signed_token_should_return_401() {
    let app = TestApp::spawn().await;
    let mut spec = TokenSpec::user("sam@example.com");
    spec.sign_with_untrusted_key = true;

    let (status, _) = get_projects(&app, Some(&spec.sign())).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn unverified_email_should_return_403() {
    let app = TestApp::spawn().await;
    let mut spec = TokenSpec::user("sam@example.com");
    spec.email_verified = false;

    let (status, body) = get_projects(&app, Some(&spec.sign())).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "email_not_verified");
}

#[tokio::test]
async fn disallowed_domain_should_return_403_domain_not_allowed() {
    let app = TestApp::spawn().await;

    let (status, body) = get_projects(&app, Some(&token_for("eve@evil.com"))).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "domain_not_allowed");
}

#[tokio::test]
async fn token_without_hd_claim_should_return_403_domain_not_allowed() {
    let app = TestApp::spawn().await;
    let mut spec = TokenSpec::user("sam@gmail.com");
    spec.hd = None;

    let (status, body) = get_projects(&app, Some(&spec.sign())).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "domain_not_allowed");
}

#[tokio::test]
async fn allowed_domains_should_come_from_configuration() {
    let app = TestApp::spawn_with(|c| c.allowed_domains = vec!["evil.com".to_owned()]).await;

    let (status, _) = get_projects(&app, Some(&token_for("eve@evil.com"))).await;

    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn first_request_should_create_the_user_once() {
    let app = TestApp::spawn().await;
    assert_eq!(app.user_count("sam@example.com").await, 0);

    get_projects(&app, Some(&token_for("Sam@Example.com"))).await;
    get_projects(&app, Some(&token_for("sam@example.com"))).await;

    assert_eq!(app.user_count("sam@example.com").await, 1);
}

#[tokio::test]
async fn health_should_not_require_a_token() {
    let app = TestApp::spawn().await;

    let (status, _) = app.get("/health", None).await;

    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn docs_should_not_require_a_token() {
    let app = TestApp::spawn().await;

    let (status, _) = app.get("/openapi.json", None).await;

    assert_eq!(status, StatusCode::OK);
}
