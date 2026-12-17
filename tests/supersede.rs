mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, token_for};
use serde_json::{Value, json};

const SAM: &str = "sam@example.com";
const KIM: &str = "kim@example.com";
const REMOTE: &str = "https://github.com/acme/widgets";
const OTHER_REMOTE: &str = "https://github.com/acme/gadgets";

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

fn adr(status: &str) -> Value {
    json!({
        "status": status,
        "title": "Use MongoDB",
        "problem_statement": "We need storage.",
        "decisions_taken": "Use MongoDB.",
        "alternate_decisions": "Postgres.",
        "consequences": "Operate a replica set.",
    })
}

fn superseding(status: &str, targets: &[&str]) -> Value {
    let mut body = adr(status);
    body["supersedes"] = json!(targets);
    body
}

async fn put(
    app: &TestApp,
    email: &str,
    project: &str,
    adr_id: &str,
    body: Value,
) -> (StatusCode, Value) {
    app.request(
        Method::PUT,
        &format!("/projects/{project}/adrs/{adr_id}"),
        Some(&token_for(email)),
        Some(body),
    )
    .await
}

/// The Project's ADRs as seen through the Link response.
async fn stored(app: &TestApp, email: &str, adr_id: &str) -> Option<Value> {
    let (_, body) = app
        .request(
            Method::POST,
            "/projects/link",
            Some(&token_for(email)),
            Some(json!({ "remote_url": REMOTE })),
        )
        .await;
    body["adrs"]
        .as_array()
        .expect("adrs")
        .iter()
        .find(|a| a["adr_id"] == adr_id)
        .cloned()
}

async fn accepted(app: &TestApp, project: &str, adr_id: &str) {
    let (status, _) = put(app, SAM, project, adr_id, adr("accepted")).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn supersede_should_mark_the_target_superseded_and_point_it_at_the_new_adr() {
    let app = TestApp::spawn().await;
    let project = link(&app, SAM, REMOTE).await;
    accepted(&app, &project, "Old_1").await;
    link(&app, KIM, REMOTE).await;
    let before = stored(&app, SAM, "Old_1").await.expect("old");

    let (status, body) = put(
        &app,
        KIM,
        &project,
        "New_1",
        superseding("accepted", &["Old_1"]),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["supersedes"], json!(["Old_1"]));
    let old = stored(&app, SAM, "Old_1").await.expect("old");
    assert_eq!(old["status"], "superseded");
    assert_eq!(old["superseded_by"], "New_1");
    assert_eq!(old["updated_by"], KIM);
    assert_eq!(old["created_by"], SAM);
    assert_ne!(old["updated_at"], before["updated_at"]);
    assert!(stored(&app, SAM, "New_1").await.is_some());
}

#[tokio::test]
async fn one_adr_should_supersede_several() {
    let app = TestApp::spawn().await;
    let project = link(&app, SAM, REMOTE).await;
    accepted(&app, &project, "Old_1").await;
    accepted(&app, &project, "Old_2").await;

    let (status, _) = put(
        &app,
        SAM,
        &project,
        "New_1",
        superseding("pending", &["Old_1", "Old_2"]),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    for id in ["Old_1", "Old_2"] {
        let old = stored(&app, SAM, id).await.expect("old");
        assert_eq!(old["status"], "superseded");
        assert_eq!(old["superseded_by"], "New_1");
    }
}

#[tokio::test]
async fn supersede_of_a_missing_target_should_fail_and_write_nothing() {
    let app = TestApp::spawn().await;
    let project = link(&app, SAM, REMOTE).await;
    accepted(&app, &project, "Old_1").await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "New_1",
        superseding("accepted", &["Old_1", "Ghost"]),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_supersede_target");
    assert_eq!(
        stored(&app, SAM, "Old_1").await.expect("old")["status"],
        "accepted"
    );
    assert!(stored(&app, SAM, "New_1").await.is_none());
}

#[tokio::test]
async fn supersede_of_a_non_accepted_target_should_fail_and_write_nothing() {
    let app = TestApp::spawn().await;
    let project = link(&app, SAM, REMOTE).await;
    accepted(&app, &project, "Good_1").await;
    put(&app, SAM, &project, "Pending_1", adr("pending")).await;
    put(&app, SAM, &project, "Rejected_1", adr("pending")).await;
    put(&app, SAM, &project, "Rejected_1", adr("rejected")).await;
    accepted(&app, &project, "Done_1").await;
    put(
        &app,
        SAM,
        &project,
        "Winner",
        superseding("accepted", &["Done_1"]),
    )
    .await;

    for bad in ["Pending_1", "Rejected_1", "Done_1"] {
        let (status, body) = put(
            &app,
            SAM,
            &project,
            "New_1",
            superseding("accepted", &["Good_1", bad]),
        )
        .await;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(body["error"]["code"], "invalid_supersede_target", "{bad}");
    }
    assert_eq!(
        stored(&app, SAM, "Good_1").await.expect("good")["status"],
        "accepted"
    );
    assert!(stored(&app, SAM, "New_1").await.is_none());
}

#[tokio::test]
async fn supersede_of_an_adr_in_another_project_should_fail_and_write_nothing() {
    let app = TestApp::spawn().await;
    let project = link(&app, SAM, REMOTE).await;
    let other = link(&app, SAM, OTHER_REMOTE).await;
    accepted(&app, &other, "Old_1").await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "New_1",
        superseding("accepted", &["Old_1"]),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_supersede_target");
    let (_, linked) = app
        .request(
            Method::POST,
            "/projects/link",
            Some(&token_for(SAM)),
            Some(json!({ "remote_url": OTHER_REMOTE })),
        )
        .await;
    assert_eq!(linked["adrs"][0]["status"], "accepted");
}

#[tokio::test]
async fn an_adr_should_not_supersede_itself() {
    let app = TestApp::spawn().await;
    let project = link(&app, SAM, REMOTE).await;
    accepted(&app, &project, "Old_1").await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Old_1",
        superseding("accepted", &["Old_1"]),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_supersede_target");
}

#[tokio::test]
async fn client_should_never_set_superseded_by_directly() {
    let app = TestApp::spawn().await;
    let project = link(&app, SAM, REMOTE).await;
    accepted(&app, &project, "Old_1").await;

    let mut body = superseding("accepted", &["Old_1"]);
    body["superseded_by"] = json!("Whatever");
    let (status, err) = put(&app, SAM, &project, "New_1", body).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["error"]["code"], "superseded_by_not_allowed");
    assert_eq!(
        stored(&app, SAM, "Old_1").await.expect("old")["status"],
        "accepted"
    );
}

#[tokio::test]
async fn resending_a_superseding_adr_should_update_it_without_error() {
    let app = TestApp::spawn().await;
    let project = link(&app, SAM, REMOTE).await;
    accepted(&app, &project, "Old_1").await;
    put(
        &app,
        SAM,
        &project,
        "New_1",
        superseding("pending", &["Old_1"]),
    )
    .await;

    let mut again = superseding("accepted", &["Old_1"]);
    again["title"] = json!("Refined");
    let (status, body) = put(&app, SAM, &project, "New_1", again).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "accepted");
    assert_eq!(body["supersedes"], json!(["Old_1"]));
}

#[tokio::test]
async fn an_update_should_not_change_what_an_adr_supersedes() {
    let app = TestApp::spawn().await;
    let project = link(&app, SAM, REMOTE).await;
    accepted(&app, &project, "Old_1").await;
    accepted(&app, &project, "Old_2").await;
    put(
        &app,
        SAM,
        &project,
        "New_1",
        superseding("pending", &["Old_1"]),
    )
    .await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "New_1",
        superseding("pending", &["Old_1", "Old_2"]),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_supersede_target");
    assert_eq!(
        stored(&app, SAM, "Old_2").await.expect("old")["status"],
        "accepted"
    );
}

#[tokio::test]
async fn duplicate_targets_should_be_treated_as_one() {
    let app = TestApp::spawn().await;
    let project = link(&app, SAM, REMOTE).await;
    accepted(&app, &project, "Old_1").await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "New_1",
        superseding("accepted", &["Old_1", "Old_1"]),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["supersedes"], json!(["Old_1"]));
}
