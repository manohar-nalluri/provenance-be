mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, token_for};
use serde_json::{Value, json};

const SAM: &str = "sam@example.com";
const KIM: &str = "kim@example.com";
const REMOTE: &str = "https://github.com/acme/widgets";

async fn link(app: &TestApp, email: &str, remote_url: &str) -> Value {
    let (status, body) = app
        .request(
            Method::POST,
            "/projects/link",
            Some(&token_for(email)),
            Some(json!({ "remote_url": remote_url })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    body
}

async fn linked_project(app: &TestApp, email: &str) -> String {
    link(app, email, REMOTE).await["project"]["id"]
        .as_str()
        .expect("id")
        .to_owned()
}

fn adr(status: &str) -> Value {
    json!({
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

async fn adrs_via_link(app: &TestApp, email: &str) -> Vec<Value> {
    link(app, email, REMOTE).await["adrs"]
        .as_array()
        .expect("adrs")
        .clone()
}

#[tokio::test]
async fn put_should_create_an_adr_and_return_it() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["adr_id"], "Sam_ADR_001");
    assert_eq!(body["project_id"], project);
    assert_eq!(body["status"], "pending");
    assert_eq!(body["title"], "Use MongoDB");
    assert_eq!(body["affects"], json!(["src/db"]));
    assert_eq!(body["spec"], "specs/storage.md");
    assert_eq!(body["supersedes"], json!([]));
    assert_eq!(body["superseded_by"], Value::Null);
}

#[tokio::test]
async fn created_adr_should_record_caller_and_server_timestamps() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (_, body) = put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    assert_eq!(body["created_by"], SAM);
    assert_eq!(body["updated_by"], SAM);
    assert_eq!(body["created_at"], body["updated_at"]);
    assert!(
        body["created_at"]
            .as_str()
            .is_some_and(|t| t.ends_with('Z'))
    );
}

#[tokio::test]
async fn update_by_another_user_should_set_updated_by_but_keep_created_by() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    link(&app, KIM, REMOTE).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    let (_, body) = put(
        &app,
        KIM,
        &project,
        "Sam_ADR_001",
        with(adr("pending"), json!({"title": "Use Mongo 7"})),
    )
    .await;

    assert_eq!(body["created_by"], SAM);
    assert_eq!(body["updated_by"], KIM);
    assert!(body["updated_at"].as_str() > body["created_at"].as_str());
}

#[tokio::test]
async fn link_response_should_include_existing_adrs() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;
    put(&app, SAM, &project, "Sam_ADR_002", adr("accepted")).await;

    let adrs = adrs_via_link(&app, KIM).await;

    let ids: Vec<&str> = adrs.iter().filter_map(|a| a["adr_id"].as_str()).collect();
    assert_eq!(ids, ["Sam_ADR_001", "Sam_ADR_002"]);
}

#[tokio::test]
async fn put_with_existing_adr_id_should_update_not_duplicate() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(adr("pending"), json!({"title": "Renamed"})),
    )
    .await;

    let adrs = adrs_via_link(&app, SAM).await;
    assert_eq!(adrs.len(), 1);
    assert_eq!(adrs[0]["title"], "Renamed");
}

#[tokio::test]
async fn same_adr_id_should_work_in_different_projects() {
    let app = TestApp::spawn().await;
    let widgets = linked_project(&app, SAM).await;
    let gadgets = link(&app, SAM, "https://github.com/acme/gadgets").await["project"]["id"]
        .as_str()
        .expect("id")
        .to_owned();

    let (first, _) = put(&app, SAM, &widgets, "Sam_ADR_001", adr("pending")).await;
    let (second, _) = put(&app, SAM, &gadgets, "Sam_ADR_001", adr("pending")).await;

    assert_eq!(first, StatusCode::OK);
    assert_eq!(second, StatusCode::OK);
    assert_eq!(adrs_via_link(&app, SAM).await.len(), 1);
}

#[tokio::test]
async fn pending_adr_should_allow_editing_every_field() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(
            adr("pending"),
            json!({
                "title": "T", "problem_statement": "P", "decisions_taken": "D",
                "alternate_decisions": "A", "consequences": "C",
                "affects": ["a"], "concepts": ["c"], "rules": ["r"], "spec": null,
            }),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["decisions_taken"], "D");
    assert_eq!(body["spec"], Value::Null);
}

#[tokio::test]
async fn pending_adr_should_be_acceptable_with_edits_in_the_same_write() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(adr("accepted"), json!({"title": "Final title"})),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "accepted");
    assert_eq!(body["title"], "Final title");
}

#[tokio::test]
async fn pending_adr_should_be_rejectable() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    let (status, body) = put(&app, SAM, &project, "Sam_ADR_001", adr("rejected")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "rejected");
}

#[tokio::test]
async fn accepted_adr_should_allow_editing_affects_concepts_rules_and_spec() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("accepted")).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(
            adr("accepted"),
            json!({
                "affects": ["src/storage"], "concepts": ["persistence"],
                "rules": ["use the driver"], "spec": "specs/new.md",
            }),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["affects"], json!(["src/storage"]));
    assert_eq!(body["concepts"], json!(["persistence"]));
    assert_eq!(body["rules"], json!(["use the driver"]));
    assert_eq!(body["spec"], "specs/new.md");
}

#[tokio::test]
async fn accepted_adr_should_reject_changes_to_each_narrative_field() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("accepted")).await;

    for field in [
        "title",
        "problem_statement",
        "decisions_taken",
        "alternate_decisions",
        "consequences",
    ] {
        let (status, body) = put(
            &app,
            SAM,
            &project,
            "Sam_ADR_001",
            with(adr("accepted"), json!({ field: "changed" })),
        )
        .await;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
        assert_eq!(body["error"]["code"], "adr_locked_field", "{field}");
    }
}

#[tokio::test]
async fn rejected_write_should_leave_the_adr_unchanged() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("accepted")).await;

    put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(
            adr("accepted"),
            json!({"title": "changed", "affects": ["x"]}),
        ),
    )
    .await;

    let adrs = adrs_via_link(&app, SAM).await;
    assert_eq!(adrs[0]["title"], "Use MongoDB");
    assert_eq!(adrs[0]["affects"], json!(["src/db"]));
}

#[tokio::test]
async fn invalid_status_transitions_should_return_422() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Accepted_1", adr("accepted")).await;
    put(&app, SAM, &project, "Rejected_1", adr("pending")).await;
    put(&app, SAM, &project, "Rejected_1", adr("rejected")).await;
    put(&app, SAM, &project, "Pending_1", adr("pending")).await;

    let cases = [
        ("Accepted_1", "pending"),
        ("Accepted_1", "rejected"),
        ("Accepted_1", "superseded"),
        ("Rejected_1", "accepted"),
        ("Rejected_1", "pending"),
        ("Pending_1", "superseded"),
    ];
    for (adr_id, to) in cases {
        let (status, body) = put(&app, SAM, &project, adr_id, adr(to)).await;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{adr_id} -> {to}");
        assert_eq!(
            body["error"]["code"], "invalid_status_transition",
            "{adr_id} -> {to}"
        );
    }
}

#[tokio::test]
async fn create_should_reject_rejected_and_superseded_status() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    for status_name in ["rejected", "superseded"] {
        let (status, body) = put(&app, SAM, &project, "Sam_ADR_001", adr(status_name)).await;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{status_name}");
        assert_eq!(body["error"]["code"], "invalid_initial_status");
    }
}

#[tokio::test]
async fn create_should_reject_client_sent_superseded_by() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(adr("accepted"), json!({"superseded_by": "Sam_ADR_009"})),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "superseded_by_not_allowed");
}

#[tokio::test]
async fn unknown_status_value_should_return_422_invalid_body() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = put(&app, SAM, &project, "Sam_ADR_001", adr("bogus")).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_body");
}

#[tokio::test]
async fn missing_title_should_return_422() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let mut body = adr("pending");
    body.as_object_mut().expect("object").remove("title");

    let (status, _) = put(&app, SAM, &project, "Sam_ADR_001", body).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn empty_title_should_return_422() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(adr("pending"), json!({"title": ""})),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_body");
}

#[tokio::test]
async fn writing_to_a_project_the_caller_is_not_linked_to_should_return_403() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    // KIM exists and has a Link to some other Project only.
    link(&app, KIM, "https://github.com/acme/gadgets").await;

    let (status, body) = put(&app, KIM, &project, "Kim_ADR_001", adr("pending")).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "not_linked");
    assert!(adrs_via_link(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn writing_after_unlinking_should_return_403() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    app.request(
        Method::DELETE,
        &format!("/projects/{project}/link"),
        Some(&token_for(SAM)),
        None,
    )
    .await;

    let (status, body) = put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "not_linked");
}

#[tokio::test]
async fn writing_to_an_unknown_project_should_return_404() {
    let app = TestApp::spawn().await;
    link(&app, SAM, REMOTE).await;

    for project in ["000000000000000000000000", "not-an-id"] {
        let (status, body) = put(&app, SAM, project, "Sam_ADR_001", adr("pending")).await;

        assert_eq!(status, StatusCode::NOT_FOUND, "{project}");
        assert_eq!(body["error"]["code"], "project_not_found", "{project}");
    }
}

#[tokio::test]
async fn put_should_require_a_token() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, _) = app
        .request(
            Method::PUT,
            &format!("/projects/{project}/adrs/Sam_ADR_001"),
            None,
            Some(adr("pending")),
        )
        .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn last_write_should_win_without_a_version_check() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    link(&app, KIM, REMOTE).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    // Both edit the same stored version; neither is rejected, the later one stays.
    put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(adr("pending"), json!({"title": "Sam's"})),
    )
    .await;
    let (status, _) = put(
        &app,
        KIM,
        &project,
        "Sam_ADR_001",
        with(adr("pending"), json!({"title": "Kim's"})),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(adrs_via_link(&app, SAM).await[0]["title"], "Kim's");
}

#[tokio::test]
async fn supersedes_should_be_rejected_until_supersede_is_supported() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_002",
        with(adr("accepted"), json!({"supersedes": ["Sam_ADR_001"]})),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_supersede_target");
}
