mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, token_for};
use serde_json::{Value, json};

const SAM: &str = "sam@example.com";
const KIM: &str = "kim@example.com";

async fn link(app: &TestApp, email: &str, remote_url: &str) -> String {
    let (status, body) = app
        .request(
            Method::POST,
            "/projects/link",
            Some(&token_for(email)),
            Some(json!({ "remote_url": remote_url })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    body["project"]["id"].as_str().expect("id").to_owned()
}

fn adr(status: &str, affects: &[&str]) -> Value {
    json!({
        "status": status,
        "title": "Use MongoDB",
        "problem_statement": "We need storage.",
        "decisions_taken": "Use MongoDB.",
        "alternate_decisions": "Postgres.",
        "consequences": "Operate a replica set.",
        "affects": affects,
        "concepts": [],
        "rules": [],
    })
}

async fn put(app: &TestApp, email: &str, project: &str, adr_id: &str, body: Value) {
    let (status, resp) = app
        .request(
            Method::PUT,
            &format!("/projects/{project}/adrs/{adr_id}"),
            Some(&token_for(email)),
            Some(body),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{resp}");
}

async fn sync(app: &TestApp, email: &str, query: &str) -> (StatusCode, Value) {
    app.get(&format!("/sync{query}"), Some(&token_for(email)))
        .await
}

fn ids(body: &Value) -> Vec<String> {
    let mut ids: Vec<String> = body["adrs"]
        .as_array()
        .expect("adrs")
        .iter()
        .map(|a| a["adr_id"].as_str().expect("adr_id").to_owned())
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn sync_without_since_should_return_every_adr_in_linked_projects() {
    let app = TestApp::spawn().await;
    let a = link(&app, SAM, "https://github.com/acme/a").await;
    let b = link(&app, SAM, "https://github.com/acme/b").await;
    put(&app, SAM, &a, "A1", adr("pending", &[])).await;
    put(&app, SAM, &b, "B1", adr("pending", &[])).await;

    let (status, body) = sync(&app, SAM, "").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&body), ["A1", "B1"]);
    assert!(body["synced_at"].is_string());
}

#[tokio::test]
async fn sync_should_return_adrs_written_after_the_previous_synced_at() {
    let app = TestApp::spawn().await;
    let p = link(&app, SAM, "https://github.com/acme/a").await;
    put(&app, SAM, &p, "A1", adr("pending", &[])).await;
    let (_, first) = sync(&app, SAM, "").await;
    let since = first["synced_at"].as_str().expect("synced_at").to_owned();

    put(&app, SAM, &p, "A2", adr("pending", &[])).await;
    let (status, second) = sync(&app, SAM, &format!("?since={since}")).await;

    assert_eq!(status, StatusCode::OK);
    assert!(ids(&second).contains(&"A2".to_owned()));
}

#[tokio::test]
async fn sync_should_overlap_so_a_just_written_adr_is_returned_again() {
    let app = TestApp::spawn().await;
    let p = link(&app, SAM, "https://github.com/acme/a").await;
    put(&app, SAM, &p, "A1", adr("pending", &[])).await;
    // `since` taken after the write: the overlap still re-returns A1.
    let (_, first) = sync(&app, SAM, "").await;
    let since = first["synced_at"].as_str().expect("synced_at").to_owned();

    let (_, second) = sync(&app, SAM, &format!("?since={since}")).await;

    assert_eq!(ids(&second), ["A1"]);
}

#[tokio::test]
async fn sync_should_not_return_adrs_older_than_since_minus_overlap() {
    let app = TestApp::spawn().await;
    let p = link(&app, SAM, "https://github.com/acme/a").await;
    put(&app, SAM, &p, "A1", adr("pending", &[])).await;
    let since = (chrono::Utc::now() + chrono::Duration::minutes(5)).to_rfc3339();

    let (status, body) = sync(&app, SAM, &format!("?since={}", since.replace('+', "%2B"))).await;

    assert_eq!(status, StatusCode::OK);
    assert!(ids(&body).is_empty());
}

#[tokio::test]
async fn sync_should_return_changed_adrs_not_only_new_ones() {
    let app = TestApp::spawn().await;
    let p = link(&app, SAM, "https://github.com/acme/a").await;
    put(&app, SAM, &p, "A1", adr("pending", &[])).await;
    let since = (chrono::Utc::now() + chrono::Duration::minutes(5)).to_rfc3339();
    let since = since.replace('+', "%2B");
    // Accept, then update Affects.
    put(&app, SAM, &p, "A1", adr("accepted", &[])).await;
    put(&app, SAM, &p, "A1", adr("accepted", &["src/new"])).await;

    let (_, body) = sync(&app, SAM, "").await;
    assert_eq!(body["adrs"][0]["status"], "accepted");
    assert_eq!(body["adrs"][0]["affects"], json!(["src/new"]));
    // A far-future `since` still excludes it, proving the filter is on updated_at.
    let (_, none) = sync(&app, SAM, &format!("?since={since}")).await;
    assert!(ids(&none).is_empty());
}

#[tokio::test]
async fn sync_should_only_return_adrs_from_linked_projects() {
    let app = TestApp::spawn().await;
    let mine = link(&app, SAM, "https://github.com/acme/a").await;
    let theirs = link(&app, KIM, "https://github.com/acme/other").await;
    put(&app, SAM, &mine, "A1", adr("pending", &[])).await;
    put(&app, KIM, &theirs, "K1", adr("pending", &[])).await;

    let (_, body) = sync(&app, SAM, "").await;

    assert_eq!(ids(&body), ["A1"]);
}

#[tokio::test]
async fn sync_should_stop_returning_a_project_after_unlinking() {
    let app = TestApp::spawn().await;
    let p = link(&app, SAM, "https://github.com/acme/a").await;
    put(&app, SAM, &p, "A1", adr("pending", &[])).await;
    let (status, _) = app
        .request(
            Method::DELETE,
            &format!("/projects/{p}/link"),
            Some(&token_for(SAM)),
            None,
        )
        .await;
    assert!(status.is_success(), "unlink failed: {status}");

    let (_, body) = sync(&app, SAM, "").await;

    assert!(ids(&body).is_empty());
}

#[tokio::test]
async fn sync_with_invalid_since_should_return_422() {
    let app = TestApp::spawn().await;

    let (status, body) = sync(&app, SAM, "?since=yesterday").await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_since");
}

#[tokio::test]
async fn sync_without_a_token_should_return_401() {
    let app = TestApp::spawn().await;

    let (status, _) = app.get("/sync", None).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
