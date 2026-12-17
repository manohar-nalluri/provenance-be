mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, token_for};
use serde_json::{Value, json};

const SAM: &str = "sam@example.com";
const KIM: &str = "kim@example.com";
const REMOTE: &str = "https://github.com/acme/widgets";

async fn link(app: &TestApp, email: &str) -> Value {
    let (status, body) = app
        .request(
            Method::POST,
            "/projects/link",
            Some(&token_for(email)),
            Some(json!({ "remote_url": REMOTE })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    body
}

async fn linked_project(app: &TestApp, email: &str) -> String {
    link(app, email).await["project"]["id"]
        .as_str()
        .expect("id")
        .to_owned()
}

fn adr(adr_id: &str, status: &str) -> Value {
    json!({
        "adr_id": adr_id,
        "status": status,
        "title": "Use MongoDB",
        "problem_statement": "We need storage.",
        "decisions_taken": "Use MongoDB.",
        "alternate_decisions": "Postgres.",
        "consequences": "Operate a replica set.",
        "affects": ["src/db"],
        "concepts": ["storage"],
        "rules": ["no raw SQL"],
        "spec": "specs/storage.md",
    })
}

fn with(mut base: Value, changes: Value) -> Value {
    for (key, value) in changes.as_object().expect("object") {
        base[key] = value.clone();
    }
    base
}

async fn bulk(app: &TestApp, email: &str, project: &str, body: Value) -> (StatusCode, Value) {
    app.request(
        Method::POST,
        &format!("/projects/{project}/adrs/bulk"),
        Some(&token_for(email)),
        Some(body),
    )
    .await
}

async fn stored(app: &TestApp, email: &str) -> Vec<Value> {
    link(app, email).await["adrs"]
        .as_array()
        .expect("adrs")
        .clone()
}

#[tokio::test]
async fn bulk_should_store_adrs_in_any_status_exactly_as_sent() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = bulk(
        &app,
        SAM,
        &project,
        json!([
            adr("A_001", "accepted"),
            adr("A_002", "rejected"),
            with(
                adr("A_003", "superseded"),
                json!({"superseded_by": "A_004"})
            ),
            with(adr("A_004", "accepted"), json!({"supersedes": ["A_003"]})),
            adr("A_005", "pending"),
        ]),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().expect("array").len(), 5);
    let adrs = stored(&app, SAM).await;
    assert_eq!(adrs.len(), 5);
    let a3 = adrs.iter().find(|a| a["adr_id"] == "A_003").expect("A_003");
    assert_eq!(a3["status"], "superseded");
    assert_eq!(a3["superseded_by"], "A_004");
    let a4 = adrs.iter().find(|a| a["adr_id"] == "A_004").expect("A_004");
    assert_eq!(a4["supersedes"], json!(["A_003"]));
    assert_eq!(a4["affects"], json!(["src/db"]));
    assert_eq!(a4["spec"], "specs/storage.md");
}

#[tokio::test]
async fn bulk_should_record_caller_and_server_timestamps() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    bulk(&app, SAM, &project, json!([adr("A_001", "accepted")])).await;

    let a = &stored(&app, SAM).await[0];
    assert_eq!(a["created_by"], SAM);
    assert_eq!(a["updated_by"], SAM);
    assert!(a["updated_at"].as_str().is_some_and(|t| t.ends_with('Z')));
}

#[tokio::test]
async fn bulk_should_ignore_client_sent_audit_fields() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    bulk(
        &app,
        SAM,
        &project,
        json!([with(
            adr("A_001", "accepted"),
            json!({"created_by": "mallory@example.com", "updated_at": "2000-01-01T00:00:00Z"})
        )]),
    )
    .await;

    let a = &stored(&app, SAM).await[0];
    assert_eq!(a["created_by"], SAM);
    assert_ne!(a["updated_at"], "2000-01-01T00:00:00Z");
}

#[tokio::test]
async fn bulk_should_overwrite_accepted_adr_ignoring_locked_fields_and_transitions() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    link(&app, KIM).await;
    bulk(&app, SAM, &project, json!([adr("A_001", "accepted")])).await;

    let (status, _) = bulk(
        &app,
        KIM,
        &project,
        json!([with(
            adr("A_001", "pending"),
            json!({"title": "Rewritten", "decisions_taken": "Something else."})
        )]),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let adrs = stored(&app, SAM).await;
    assert_eq!(adrs.len(), 1);
    assert_eq!(adrs[0]["title"], "Rewritten");
    assert_eq!(adrs[0]["status"], "pending");
    assert_eq!(adrs[0]["created_by"], SAM);
    assert_eq!(adrs[0]["updated_by"], KIM);
    assert!(adrs[0]["updated_at"].as_str() > adrs[0]["created_at"].as_str());
}

#[tokio::test]
async fn bulk_with_an_empty_array_should_succeed_and_store_nothing() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = bulk(&app, SAM, &project, json!([])).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!([]));
}

#[tokio::test]
async fn bulk_with_an_invalid_status_should_422_and_write_nothing() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = bulk(
        &app,
        SAM,
        &project,
        json!([adr("A_001", "accepted"), adr("A_002", "bogus")]),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_body");
    assert!(stored(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn bulk_with_a_missing_required_field_should_422_and_write_nothing() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let mut broken = adr("A_002", "accepted");
    broken
        .as_object_mut()
        .expect("object")
        .remove("consequences");

    let (status, _) = bulk(
        &app,
        SAM,
        &project,
        json!([adr("A_001", "accepted"), broken]),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(stored(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn bulk_with_a_missing_adr_id_or_empty_title_should_422() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let mut no_id = adr("x", "accepted");
    no_id.as_object_mut().expect("object").remove("adr_id");

    let (s1, _) = bulk(&app, SAM, &project, json!([no_id])).await;
    let (s2, _) = bulk(
        &app,
        SAM,
        &project,
        json!([with(adr("A_001", "accepted"), json!({"title": ""}))]),
    )
    .await;

    assert_eq!(s1, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(s2, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(stored(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn bulk_with_a_duplicate_adr_id_should_422_and_write_nothing() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, _) = bulk(
        &app,
        SAM,
        &project,
        json!([adr("A_001", "accepted"), adr("A_001", "pending")]),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(stored(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn bulk_when_not_linked_should_403() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = bulk(&app, KIM, &project, json!([adr("A_001", "accepted")])).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "not_linked");
    assert!(stored(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn bulk_to_an_unknown_project_should_404() {
    let app = TestApp::spawn().await;
    linked_project(&app, SAM).await;

    let (status, body) = bulk(
        &app,
        SAM,
        "665f1c2e9b1e8a3d4c5b6a79",
        json!([adr("A_001", "accepted")]),
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "project_not_found");
}

#[tokio::test]
async fn bulk_without_a_token_should_401() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, _) = app
        .request(
            Method::POST,
            &format!("/projects/{project}/adrs/bulk"),
            None,
            Some(json!([])),
        )
        .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
