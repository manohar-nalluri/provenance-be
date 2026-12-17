//! Concepts and their Aliases: create-or-merge by normalized name, one shared namespace per
//! Project, and the Concept Glossary listing.

mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, token_for};
use serde_json::{Value, json};

const SAM: &str = "sam@example.com";
const KIM: &str = "kim@example.com";
const REMOTE: &str = "https://github.com/acme/widgets";

async fn linked_project(app: &TestApp, email: &str) -> String {
    let (status, body) = app
        .request(
            Method::POST,
            "/projects/link",
            Some(&token_for(email)),
            Some(json!({ "remote_url": REMOTE })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    body["project"]["id"].as_str().expect("id").to_owned()
}

/// `PUT /projects/{project}/concepts/{concept}`; `concept` is URL-encoded here.
async fn put_concept(
    app: &TestApp,
    email: &str,
    project: &str,
    concept: &str,
    aliases: &[&str],
) -> (StatusCode, Value) {
    let encoded = urlencoding(concept);
    app.request(
        Method::PUT,
        &format!("/projects/{project}/concepts/{encoded}"),
        Some(&token_for(email)),
        Some(json!({ "aliases": aliases })),
    )
    .await
}

fn urlencoding(segment: &str) -> String {
    segment
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn glossary(app: &TestApp, email: &str, project: &str) -> (StatusCode, Value) {
    app.get(
        &format!("/projects/{project}/concepts"),
        Some(&token_for(email)),
    )
    .await
}

#[tokio::test]
async fn put_should_create_a_concept_with_its_aliases() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = put_concept(&app, SAM, &project, "Tax Rounding", &["rounding"]).await;

    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["project_id"], project.as_str());
    assert_eq!(body["concept"], "Tax Rounding");
    assert_eq!(body["aliases"], json!(["rounding"]));
    assert_eq!(body["created_by"], SAM);
    assert_eq!(body["updated_by"], SAM);
    assert_eq!(body["created_at"], body["updated_at"]);
}

#[tokio::test]
async fn put_with_the_same_name_in_another_case_and_spacing_should_merge_aliases() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    linked_project(&app, KIM).await;
    put_concept(&app, SAM, &project, "Tax Rounding", &["rounding"]).await;

    let (status, body) = put_concept(
        &app,
        KIM,
        &project,
        "  tax   ROUNDING ",
        &["Banker's rounding"],
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["concept"], "Tax Rounding");
    assert_eq!(body["aliases"], json!(["rounding", "Banker's rounding"]));
    assert_eq!(body["created_by"], SAM);
    assert_eq!(body["updated_by"], KIM);
    assert_ne!(body["updated_at"], body["created_at"]);
    let (_, list) = glossary(&app, SAM, &project).await;
    assert_eq!(list.as_array().expect("list").len(), 1);
}

#[tokio::test]
async fn put_adding_only_aliases_the_concept_has_should_be_a_no_op() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    linked_project(&app, KIM).await;
    let (_, created) = put_concept(&app, SAM, &project, "Tax Rounding", &["rounding"]).await;

    let (status, body) = put_concept(
        &app,
        KIM,
        &project,
        "tax rounding",
        &["ROUNDING", "Tax Rounding"],
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["aliases"], json!(["rounding"]));
    assert_eq!(body["updated_by"], SAM);
    assert_eq!(body["updated_at"], created["updated_at"]);
}

#[tokio::test]
async fn put_with_an_alias_that_is_another_concepts_name_should_be_alias_taken() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put_concept(&app, SAM, &project, "Invoice", &[]).await;

    let (status, body) = put_concept(
        &app,
        SAM,
        &project,
        "Tax Rounding",
        &["rounding", " invoice"],
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "alias_taken");
    assert_eq!(
        body["error"]["details"],
        json!({ "key": "invoice", "concept": "Invoice" })
    );
    let (_, list) = glossary(&app, SAM, &project).await;
    assert_eq!(
        list.as_array().expect("list").len(),
        1,
        "nothing written: {list}"
    );
}

#[tokio::test]
async fn put_with_a_name_that_is_another_concepts_alias_should_be_alias_taken() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    linked_project(&app, KIM).await;
    put_concept(&app, SAM, &project, "Tax Rounding", &["Rounding"]).await;

    let (status, body) = put_concept(&app, KIM, &project, "rounding", &["new alias"]).await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "alias_taken");
    assert_eq!(
        body["error"]["details"],
        json!({ "key": "rounding", "concept": "Tax Rounding" })
    );
    let (_, list) = glossary(&app, SAM, &project).await;
    assert_eq!(list[0]["aliases"], json!(["Rounding"]), "nothing written");
}

#[tokio::test]
async fn adding_an_alias_owned_by_another_concept_should_write_none_of_the_aliases() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put_concept(&app, SAM, &project, "Invoice", &["bill"]).await;
    put_concept(&app, SAM, &project, "Tax Rounding", &[]).await;

    let (status, body) =
        put_concept(&app, SAM, &project, "Tax Rounding", &["rounding", "BILL"]).await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["details"],
        json!({ "key": "bill", "concept": "Invoice" })
    );
    let (_, list) = glossary(&app, SAM, &project).await;
    assert_eq!(list[1]["concept"], "Tax Rounding");
    assert_eq!(list[1]["aliases"], json!([]));
}

#[tokio::test]
async fn concurrent_writers_adding_the_same_alias_to_different_concepts_should_leave_one_winner() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    linked_project(&app, KIM).await;
    put_concept(&app, SAM, &project, "Invoice", &[]).await;
    put_concept(&app, SAM, &project, "Receipt", &[]).await;

    for round in 0..10 {
        let alias = format!("document {round}");
        let aliases = [alias.as_str()];
        let (a, b) = tokio::join!(
            put_concept(&app, SAM, &project, "Invoice", &aliases),
            put_concept(&app, KIM, &project, "Receipt", &aliases),
        );

        let mut statuses = [a.0, b.0];
        statuses.sort();
        assert_eq!(
            statuses,
            [StatusCode::OK, StatusCode::CONFLICT],
            "{a:?} {b:?}"
        );
    }
    let (_, list) = glossary(&app, SAM, &project).await;
    let owners: usize = list
        .as_array()
        .expect("list")
        .iter()
        .map(|c| c["aliases"].as_array().expect("aliases").len())
        .sum();
    assert_eq!(
        owners, 10,
        "each Alias belongs to exactly one Concept: {list}"
    );
}

#[tokio::test]
async fn concurrent_writers_creating_concepts_with_the_same_alias_should_leave_one_winner() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    linked_project(&app, KIM).await;

    for round in 0..10 {
        let alias = format!("shared {round}");
        let aliases = [alias.as_str()];
        let (left, right) = (format!("left {round}"), format!("right {round}"));
        let (a, b) = tokio::join!(
            put_concept(&app, SAM, &project, &left, &aliases),
            put_concept(&app, KIM, &project, &right, &aliases),
        );

        let mut statuses = [a.0, b.0];
        statuses.sort();
        assert_eq!(
            statuses,
            [StatusCode::CREATED, StatusCode::CONFLICT],
            "{a:?} {b:?}"
        );
    }
    let (_, list) = glossary(&app, SAM, &project).await;
    assert_eq!(list.as_array().expect("list").len(), 10);
}

#[tokio::test]
async fn concept_names_and_aliases_should_be_bounded() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let long = "x".repeat(101);
    let padded = format!("  {}  ", "y".repeat(100));
    let many: Vec<String> = (0..51).map(|i| format!("alias {i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();

    let cases: [(&str, &[&str], &str); 4] = [
        (&long, &[], "invalid_concept_name"),
        ("   ", &[], "invalid_concept_name"),
        ("Tax Rounding", &[&long], "invalid_alias"),
        ("Tax Rounding", &many, "too_many_aliases"),
    ];
    for (name, aliases, code) in cases {
        let (status, body) = put_concept(&app, SAM, &project, name, aliases).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}: {body}");
        assert_eq!(body["error"]["code"], code);
    }

    let (status, body) = put_concept(&app, SAM, &project, &padded, &[" a  b "]).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "100 characters after trimming: {body}"
    );
    assert_eq!(body["aliases"], json!(["a b"]));
}

#[tokio::test]
async fn adding_aliases_beyond_fifty_in_total_should_be_too_many_aliases() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let first: Vec<String> = (0..50).map(|i| format!("alias {i}")).collect();
    let first: Vec<&str> = first.iter().map(String::as_str).collect();
    let (status, _) = put_concept(&app, SAM, &project, "Tax Rounding", &first).await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = put_concept(&app, SAM, &project, "Tax Rounding", &["one more"]).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "too_many_aliases");
}

#[tokio::test]
async fn get_should_list_the_concept_glossary() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put_concept(&app, SAM, &project, "Tax Rounding", &["rounding"]).await;
    put_concept(&app, SAM, &project, "invoice", &[]).await;

    let (status, body) = glossary(&app, SAM, &project).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let names: Vec<&str> = body
        .as_array()
        .expect("list")
        .iter()
        .map(|c| c["concept"].as_str().expect("concept"))
        .collect();
    assert_eq!(names, ["invoice", "Tax Rounding"]);
    assert_eq!(body[1]["aliases"], json!(["rounding"]));
}

#[tokio::test]
async fn concepts_should_be_refused_without_a_link_to_the_project() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let other = "000000000000000000000000";

    let (status, body) = put_concept(&app, "eve@example.com", &project, "Tax Rounding", &[]).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::FORBIDDEN, &json!("not_linked"))
    );
    let (status, body) = glossary(&app, "eve@example.com", &project).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::FORBIDDEN, &json!("not_linked"))
    );
    let (status, body) = glossary(&app, SAM, other).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::NOT_FOUND, &json!("project_not_found"))
    );
}

#[tokio::test]
async fn concepts_should_be_separate_per_project() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let (_, other) = app
        .request(
            Method::POST,
            "/projects/link",
            Some(&token_for(SAM)),
            Some(json!({ "remote_url": "https://github.com/acme/gadgets" })),
        )
        .await;
    let other = other["project"]["id"].as_str().expect("id").to_owned();
    put_concept(&app, SAM, &project, "Tax Rounding", &["rounding"]).await;

    let (status, body) = put_concept(&app, SAM, &other, "Rounding", &[]).await;

    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, list) = glossary(&app, SAM, &other).await;
    assert_eq!(list.as_array().expect("list").len(), 1);
}
