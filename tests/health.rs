mod common;

use axum::http::StatusCode;
use common::TestApp;

#[tokio::test]
async fn health_should_return_ok_without_auth_when_mongo_is_reachable() {
    let app = TestApp::spawn().await;

    let (status, body) = app.get("/health", None).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, serde_json::json!({"status": "ok", "mongo": true}));
}

#[tokio::test]
async fn unknown_route_should_return_json_error_body() {
    let app = TestApp::spawn().await;

    let (status, body) = app.get("/nope", None).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "not_found");
    assert!(body["error"]["message"].is_string());
}

#[tokio::test]
async fn docs_should_be_served_without_auth_when_enabled() {
    let app = TestApp::spawn_with(|c| c.enable_docs = true).await;

    let (spec_status, spec) = app.get("/openapi.json", None).await;
    let (docs_status, _) = app
        .request_raw(axum::http::Method::GET, "/docs/", None, None)
        .await;

    assert_eq!(spec_status, StatusCode::OK);
    assert!(spec["paths"]["/health"].is_object());
    assert_eq!(docs_status, StatusCode::OK);
}

#[tokio::test]
async fn docs_should_return_404_when_disabled() {
    let app = TestApp::spawn_with(|c| c.enable_docs = false).await;

    let (spec_status, _) = app.get("/openapi.json", None).await;
    let (docs_status, _) = app
        .request_raw(axum::http::Method::GET, "/docs/", None, None)
        .await;

    assert_eq!(spec_status, StatusCode::NOT_FOUND);
    assert_eq!(docs_status, StatusCode::NOT_FOUND);
}
