mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, token_for};
use serde_json::{Value, json};

const SAM: &str = "sam@example.com";
const KIM: &str = "kim@example.com";
const REMOTE: &str = "https://github.com/acme/widgets";
const SPEC_ID: &str = "3fa9c2d1_Spec_004_tax-rounding";

async fn linked_project(app: &TestApp, email: &str, remote_url: &str) -> String {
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

fn spec(title: &str, content: &str) -> Value {
    json!({ "title": title, "content": content })
}

async fn put_spec(
    app: &TestApp,
    email: &str,
    project: &str,
    spec_id: &str,
    body: Value,
) -> (StatusCode, Value) {
    app.request(
        Method::PUT,
        &format!("/projects/{project}/specs/{spec_id}"),
        Some(&token_for(email)),
        Some(body),
    )
    .await
}

#[tokio::test]
async fn put_should_create_a_spec_and_return_it() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;

    let (status, body) = put_spec(
        &app,
        SAM,
        &project,
        SPEC_ID,
        spec("Tax rounding", "# Tax rounding\n\nRound half up."),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["project_id"], project);
    assert_eq!(body["spec_id"], SPEC_ID);
    assert_eq!(body["title"], "Tax rounding");
    assert_eq!(body["content"], "# Tax rounding\n\nRound half up.");
}

#[tokio::test]
async fn created_spec_should_record_creator_and_server_timestamps() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;

    let (_, body) = put_spec(&app, SAM, &project, SPEC_ID, spec("Tax rounding", "Body")).await;

    assert_eq!(body["created_by"], SAM);
    assert_eq!(body["created_at"], body["updated_at"]);
    assert!(
        body["created_at"]
            .as_str()
            .is_some_and(|t| t.ends_with('Z'))
    );
}

#[tokio::test]
async fn identical_re_upload_should_succeed_and_return_the_stored_spec() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;
    linked_project(&app, KIM, REMOTE).await;
    let (_, first) = put_spec(&app, SAM, &project, SPEC_ID, spec("Tax rounding", "Body")).await;

    let (status, body) = put_spec(&app, KIM, &project, SPEC_ID, spec("Tax rounding", "Body")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, first);
}

#[tokio::test]
async fn re_upload_with_different_content_should_be_a_conflict_and_change_nothing() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;
    let (_, first) = put_spec(&app, SAM, &project, SPEC_ID, spec("Tax rounding", "Body")).await;

    let (content_status, content_body) =
        put_spec(&app, SAM, &project, SPEC_ID, spec("Tax rounding", "Other")).await;
    let (title_status, _) = put_spec(&app, SAM, &project, SPEC_ID, spec("Rounding", "Body")).await;

    assert_eq!(content_status, StatusCode::CONFLICT);
    assert_eq!(content_body["error"]["code"], "spec_conflict");
    assert_eq!(title_status, StatusCode::CONFLICT);
    let (_, stored) = put_spec(&app, SAM, &project, SPEC_ID, spec("Tax rounding", "Body")).await;
    assert_eq!(stored, first);
}

#[tokio::test]
async fn well_formed_spec_ids_should_be_accepted() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;
    let long_name = format!("0123abcd_Spec_001_{}", "a".repeat(200 - 18));
    let ids = [
        "3fa9c2d1_Spec_004_tax-rounding",
        "00000000_Spec_1234_x",
        "abcdef12_Spec_999_v2-api-3",
        long_name.as_str(),
    ];

    for id in ids {
        let (status, body) = put_spec(&app, SAM, &project, id, spec("T", "C")).await;
        assert_eq!(status, StatusCode::CREATED, "{id}: {body}");
    }
}

#[tokio::test]
async fn malformed_spec_ids_should_be_refused() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;
    let too_long = format!("0123abcd_Spec_001_{}", "a".repeat(200 - 17));
    let ids = [
        "specs-tax.md",
        "3FA9C2D1_Spec_004_tax-rounding",
        "3fa9c2d_Spec_004_tax-rounding",
        "3fa9c2d1x_Spec_004_tax-rounding",
        "3fa9c2d1_spec_004_tax-rounding",
        "3fa9c2d1_Spec_04_tax-rounding",
        "3fa9c2d1_Spec_004_",
        "3fa9c2d1_Spec_004",
        "3fa9c2d1_Spec_004_Tax-Rounding",
        "3fa9c2d1_Spec_004_tax_rounding",
        "3fa9c2d1_Spec_004_tax--rounding",
        "3fa9c2d1_Spec_004_-tax",
        "3fa9c2d1_Spec_004_tax-",
        "3fa9c2d1_Spec_00a_tax",
        too_long.as_str(),
    ];

    for id in ids {
        let (status, body) = put_spec(&app, SAM, &project, id, spec("T", "C")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{id}");
        assert_eq!(body["error"]["code"], "invalid_spec_id", "{id}");
    }
}

#[tokio::test]
async fn title_should_be_1_to_500_characters() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;

    let (empty, empty_body) = put_spec(&app, SAM, &project, SPEC_ID, spec("", "C")).await;
    let (long, long_body) =
        put_spec(&app, SAM, &project, SPEC_ID, spec(&"é".repeat(501), "C")).await;
    let (max, _) = put_spec(&app, SAM, &project, SPEC_ID, spec(&"é".repeat(500), "C")).await;

    assert_eq!(empty, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(empty_body["error"]["code"], "invalid_spec_title");
    assert_eq!(long, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(long_body["error"]["code"], "invalid_spec_title");
    assert_eq!(max, StatusCode::CREATED);
}

#[tokio::test]
async fn content_should_be_1_byte_to_1_mib() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;
    const MIB: usize = 1024 * 1024;

    let (empty, empty_body) = put_spec(&app, SAM, &project, SPEC_ID, spec("T", "")).await;
    let (big, big_body) = put_spec(
        &app,
        SAM,
        &project,
        SPEC_ID,
        spec("T", &"x".repeat(MIB + 1)),
    )
    .await;
    let (max, _) = put_spec(&app, SAM, &project, SPEC_ID, spec("T", &"x".repeat(MIB))).await;

    assert_eq!(empty, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(empty_body["error"]["code"], "invalid_spec_content");
    assert_eq!(big, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(big_body["error"]["code"], "invalid_spec_content");
    assert_eq!(max, StatusCode::CREATED);
}

#[tokio::test]
async fn get_should_return_one_spec_to_any_linked_user() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;
    linked_project(&app, KIM, REMOTE).await;
    let (_, created) = put_spec(&app, SAM, &project, SPEC_ID, spec("Tax rounding", "Body")).await;

    let (status, body) = app
        .get(
            &format!("/projects/{project}/specs/{SPEC_ID}"),
            Some(&token_for(KIM)),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, created);
}

#[tokio::test]
async fn get_of_a_missing_spec_should_be_not_found() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;

    let (status, body) = app
        .get(
            &format!("/projects/{project}/specs/{SPEC_ID}"),
            Some(&token_for(SAM)),
        )
        .await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "spec_not_found");
}

#[tokio::test]
async fn list_should_return_the_projects_specs_ordered_by_spec_id() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;
    let other = linked_project(&app, SAM, "https://github.com/acme/gadgets").await;
    put_spec(&app, SAM, &project, "3fa9c2d1_Spec_002_b", spec("B", "b")).await;
    put_spec(&app, SAM, &project, "3fa9c2d1_Spec_001_a", spec("A", "a")).await;
    put_spec(&app, SAM, &other, "3fa9c2d1_Spec_003_c", spec("C", "c")).await;

    let (status, body) = app
        .get(&format!("/projects/{project}/specs"), Some(&token_for(SAM)))
        .await;

    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = body
        .as_array()
        .expect("array")
        .iter()
        .map(|s| s["spec_id"].as_str().expect("spec_id"))
        .collect();
    assert_eq!(ids, ["3fa9c2d1_Spec_001_a", "3fa9c2d1_Spec_002_b"]);
    assert_eq!(body[0]["title"], "A");
    assert_eq!(body[0]["content"], "a");
}

#[tokio::test]
async fn list_of_a_project_without_specs_should_be_empty() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;

    let (status, body) = app
        .get(&format!("/projects/{project}/specs"), Some(&token_for(SAM)))
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!([]));
}

#[tokio::test]
async fn spec_endpoints_should_refuse_users_without_a_link() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;
    put_spec(&app, SAM, &project, SPEC_ID, spec("T", "C")).await;
    let kim = token_for(KIM);

    let (put_status, put_body) = put_spec(&app, KIM, &project, SPEC_ID, spec("T", "C")).await;
    let (get_status, get_body) = app
        .get(&format!("/projects/{project}/specs/{SPEC_ID}"), Some(&kim))
        .await;
    let (list_status, list_body) = app
        .get(&format!("/projects/{project}/specs"), Some(&kim))
        .await;

    for (status, body) in [
        (put_status, put_body),
        (get_status, get_body),
        (list_status, list_body),
    ] {
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["error"]["code"], "not_linked");
    }
}

#[tokio::test]
async fn spec_endpoints_should_report_unknown_projects() {
    let app = TestApp::spawn().await;
    let missing = "665f1c2e9b1e8a3d4c5b6a79";
    let sam = token_for(SAM);

    let (put_status, _) = put_spec(&app, SAM, missing, SPEC_ID, spec("T", "C")).await;
    let (get_status, _) = app
        .get(&format!("/projects/{missing}/specs/{SPEC_ID}"), Some(&sam))
        .await;
    let (list_status, list_body) = app
        .get(&format!("/projects/{missing}/specs"), Some(&sam))
        .await;

    assert_eq!(put_status, StatusCode::NOT_FOUND);
    assert_eq!(get_status, StatusCode::NOT_FOUND);
    assert_eq!(list_status, StatusCode::NOT_FOUND);
    assert_eq!(list_body["error"]["code"], "project_not_found");
}

#[tokio::test]
async fn spec_endpoints_should_require_sign_in() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;

    let (status, body) = app.get(&format!("/projects/{project}/specs"), None).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "missing_token");
}

#[tokio::test]
async fn concurrent_identical_uploads_should_create_one_spec_and_both_succeed() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;

    let ((a, _), (b, _)) = tokio::join!(
        put_spec(&app, SAM, &project, SPEC_ID, spec("T", "C")),
        put_spec(&app, SAM, &project, SPEC_ID, spec("T", "C")),
    );

    let mut statuses = [a, b];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CREATED]);
}

#[tokio::test]
async fn a_one_mib_spec_should_fit_in_the_request_even_after_json_escaping() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM, REMOTE).await;
    // Every `"` doubles in JSON: the body is over 2 MiB, axum's default limit.
    let content = "\"".repeat(1024 * 1024);

    let (status, body) =
        put_spec(&app, SAM, &project, SPEC_ID, spec("Tax rounding", &content)).await;

    assert_eq!(status, StatusCode::CREATED, "{body}");
}
