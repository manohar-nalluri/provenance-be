mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, token_for};
use serde_json::{Value, json};

const SAM: &str = "sam@example.com";
const KIM: &str = "kim@example.com";
const REMOTE: &str = "https://github.com/acme/widgets";
const SPEC_ID: &str = "3fa9c2d1_Spec_004_storage";
const OTHER_SPEC_ID: &str = "3fa9c2d1_Spec_005_new-storage";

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

/// A Project linked to `email`, holding the Specs and Concepts that `adr` cites.
async fn linked_project(app: &TestApp, email: &str) -> String {
    let project = link(app, email, REMOTE).await["project"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    seed(app, email, &project).await;
    project
}

/// Uploads the Specs and Concepts the ADRs in these tests cite.
async fn seed(app: &TestApp, email: &str, project: &str) {
    for spec_id in [SPEC_ID, OTHER_SPEC_ID] {
        let (status, _) = app
            .request(
                Method::PUT,
                &format!("/projects/{project}/specs/{spec_id}"),
                Some(&token_for(email)),
                Some(json!({ "title": spec_id, "content": "Body" })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{spec_id}");
    }
    for (concept, aliases) in [
        ("Storage", json!(["persistence layer"])),
        ("Persistence", json!([])),
    ] {
        let (status, _) = app
            .request(
                Method::PUT,
                &format!("/projects/{project}/concepts/{concept}"),
                Some(&token_for(email)),
                Some(json!({ "aliases": aliases })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{concept}");
    }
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
        "concepts": ["Storage"],
        "rules": ["no raw SQL"],
        "spec": SPEC_ID,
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
    assert_eq!(body["spec"], SPEC_ID);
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
    seed(&app, SAM, &gadgets).await;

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
                "affects": ["a"], "concepts": ["Persistence"], "rules": ["r"], "spec": null,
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
async fn accepted_adr_should_allow_editing_affects_concepts_and_rules() {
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
                "affects": ["src/storage"], "concepts": ["Persistence"],
                "rules": ["use the driver"],
            }),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["affects"], json!(["src/storage"]));
    assert_eq!(body["concepts"], json!(["Persistence"]));
    assert_eq!(body["rules"], json!(["use the driver"]));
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
async fn supersedes_should_reject_a_missing_target() {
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

#[tokio::test]
async fn spec_that_is_not_a_spec_id_should_return_422_invalid_spec_id() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(adr("pending"), json!({"spec": "specs/storage.md"})),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_spec_id");
    assert!(adrs_via_link(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn spec_the_project_does_not_have_should_return_422_spec_not_found() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(
            adr("pending"),
            json!({"spec": "3fa9c2d1_Spec_999_never-uploaded"}),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "spec_not_found");
    assert!(adrs_via_link(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn spec_of_another_project_should_return_422_spec_not_found() {
    let app = TestApp::spawn().await;
    let widgets = linked_project(&app, SAM).await;
    let gadgets = link(&app, SAM, "https://github.com/acme/gadgets").await["project"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    app.request(
        Method::PUT,
        &format!("/projects/{gadgets}/specs/3fa9c2d1_Spec_007_gadgets-only"),
        Some(&token_for(SAM)),
        Some(json!({ "title": "Gadgets", "content": "Body" })),
    )
    .await;

    let (status, body) = put(
        &app,
        SAM,
        &widgets,
        "Sam_ADR_001",
        with(
            adr("pending"),
            json!({"spec": "3fa9c2d1_Spec_007_gadgets-only"}),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "spec_not_found");
}

#[tokio::test]
async fn unknown_concepts_should_return_422_unknown_concept_listing_them() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(
            adr("pending"),
            json!({"concepts": ["Storage", "Billing", "tax rounding"]}),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "unknown_concept");
    assert_eq!(
        body["error"]["details"]["unknown"],
        json!(["Billing", "tax rounding"])
    );
    assert!(adrs_via_link(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn concepts_should_be_stored_as_concept_names_without_duplicates() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(
            adr("pending"),
            json!({"concepts": ["Persistence  Layer", "persistence", "STORAGE"]}),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["concepts"], json!(["Storage", "Persistence"]));
    assert_eq!(
        adrs_via_link(&app, SAM).await[0]["concepts"],
        json!(["Storage", "Persistence"])
    );
}

#[tokio::test]
async fn accepted_adr_should_reject_changes_to_its_spec() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("accepted")).await;

    for spec in [json!(OTHER_SPEC_ID), Value::Null] {
        let (status, body) = put(
            &app,
            SAM,
            &project,
            "Sam_ADR_001",
            with(adr("accepted"), json!({ "spec": spec })),
        )
        .await;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{spec}");
        assert_eq!(body["error"]["code"], "adr_locked_field", "{spec}");
    }
    assert_eq!(adrs_via_link(&app, SAM).await[0]["spec"], SPEC_ID);
}

#[tokio::test]
async fn pending_adr_should_allow_changing_its_spec() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    let (status, body) = put(
        &app,
        SAM,
        &project,
        "Sam_ADR_001",
        with(adr("pending"), json!({ "spec": OTHER_SPEC_ID })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["spec"], OTHER_SPEC_ID);
}

#[tokio::test]
async fn adr_without_a_spec_should_be_valid() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let mut body = adr("accepted");
    body.as_object_mut().expect("object").remove("spec");

    let (status, body) = put(&app, SAM, &project, "Sam_ADR_001", body).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["spec"], Value::Null);
}

fn rule_check(pattern: &str, status: &str) -> Value {
    json!({
        "rule": 1,
        "language": "rust",
        "pattern": pattern,
        "message": "Use the repository, not raw SQL.",
        "status": status,
    })
}

#[tokio::test]
async fn put_should_store_rule_checks_and_return_them() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let body = with(adr("pending"), json!({ "rule_checks": [rule_check("sqlx::query($$$A)", "pending")] }));

    let (status, stored) = put(&app, SAM, &project, "Sam_ADR_001", body).await;

    assert_eq!(status, StatusCode::OK, "{stored}");
    assert_eq!(stored["rule_checks"], json!([rule_check("sqlx::query($$$A)", "pending")]));
    let listed = adrs_via_link(&app, SAM).await;
    assert_eq!(listed[0]["rule_checks"], json!([rule_check("sqlx::query($$$A)", "pending")]));
}

#[tokio::test]
async fn an_adr_without_rule_checks_should_return_an_empty_list() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (_, stored) = put(&app, SAM, &project, "Sam_ADR_001", adr("pending")).await;

    assert_eq!(stored["rule_checks"], json!([]));
}

#[tokio::test]
async fn rule_checks_of_an_accepted_adr_may_change_like_its_rules() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put(&app, SAM, &project, "Sam_ADR_001", adr("accepted")).await;

    let body = with(adr("accepted"), json!({ "rule_checks": [rule_check("sqlx::query($$$A)", "pending")] }));
    let (status, stored) = put(&app, SAM, &project, "Sam_ADR_001", body).await;

    assert_eq!(status, StatusCode::OK, "{stored}");
    assert_eq!(stored["rule_checks"][0]["status"], "pending");
}

#[tokio::test]
async fn a_rule_check_without_a_pattern_should_be_rejected() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let body = with(adr("pending"), json!({ "rule_checks": [rule_check("  ", "pending")] }));

    let (status, _) = put(&app, SAM, &project, "Sam_ADR_001", body).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}
