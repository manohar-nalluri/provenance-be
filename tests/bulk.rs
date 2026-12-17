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
        "spec": "3fa9c2d1_Spec_001_storage",
    })
}

fn with(mut base: Value, changes: Value) -> Value {
    for (key, value) in changes.as_object().expect("object") {
        base[key] = value.clone();
    }
    base
}

/// Initial Upload of ADRs only.
async fn bulk(app: &TestApp, email: &str, project: &str, adrs: Value) -> (StatusCode, Value) {
    upload(app, email, project, json!({ "adrs": adrs })).await
}

/// Initial Upload with any mix of `specs`, `concepts` and `adrs`.
async fn upload(app: &TestApp, email: &str, project: &str, body: Value) -> (StatusCode, Value) {
    app.request(
        Method::POST,
        &format!("/projects/{project}/bulk"),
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
    assert_eq!(body["adrs"].as_array().expect("array").len(), 5);
    let adrs = stored(&app, SAM).await;
    assert_eq!(adrs.len(), 5);
    let a3 = adrs.iter().find(|a| a["adr_id"] == "A_003").expect("A_003");
    assert_eq!(a3["status"], "superseded");
    assert_eq!(a3["superseded_by"], "A_004");
    let a4 = adrs.iter().find(|a| a["adr_id"] == "A_004").expect("A_004");
    assert_eq!(a4["supersedes"], json!(["A_003"]));
    assert_eq!(a4["affects"], json!(["src/db"]));
    assert_eq!(a4["spec"], "3fa9c2d1_Spec_001_storage");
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
async fn bulk_with_an_empty_body_should_succeed_and_store_nothing() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = upload(&app, SAM, &project, json!({})).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "specs": [], "concepts": [], "adrs": [] }));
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
            &format!("/projects/{project}/bulk"),
            None,
            Some(json!({})),
        )
        .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

const SPEC_ID: &str = "3fa9c2d1_Spec_004_tax-rounding";

fn spec(spec_id: &str, content: &str) -> Value {
    json!({ "spec_id": spec_id, "title": "Tax rounding", "content": content })
}

fn concept(name: &str, aliases: Value) -> Value {
    json!({ "concept": name, "aliases": aliases })
}

async fn specs(app: &TestApp, email: &str, project: &str) -> Vec<Value> {
    let (status, body) = app
        .get(
            &format!("/projects/{project}/specs"),
            Some(&token_for(email)),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    body.as_array().expect("specs").clone()
}

async fn concepts(app: &TestApp, email: &str, project: &str) -> Vec<Value> {
    let (status, body) = app
        .get(
            &format!("/projects/{project}/concepts"),
            Some(&token_for(email)),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    body.as_array().expect("concepts").clone()
}

async fn put_concept(app: &TestApp, project: &str, name: &str, aliases: Value) {
    let (status, _) = app
        .request(
            Method::PUT,
            &format!("/projects/{project}/concepts/{}", name.replace(' ', "%20")),
            Some(&token_for(SAM)),
            Some(json!({ "aliases": aliases })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
}

async fn assert_nothing_stored(app: &TestApp, project: &str) {
    assert!(specs(app, SAM, project).await.is_empty());
    assert!(concepts(app, SAM, project).await.is_empty());
    assert!(stored(app, SAM).await.is_empty());
}

fn citing_adr() -> Value {
    with(
        adr("A_001", "accepted"),
        json!({ "spec": SPEC_ID, "concepts": ["Tax Rounding"] }),
    )
}

#[tokio::test]
async fn bulk_should_write_a_spec_a_concept_and_the_adr_that_cites_them_in_one_request() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, body) = upload(
        &app,
        SAM,
        &project,
        json!({
            "specs": [spec(SPEC_ID, "# Tax rounding")],
            "concepts": [concept("Tax Rounding", json!(["rounding"]))],
            "adrs": [citing_adr()],
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["specs"][0]["spec_id"], SPEC_ID);
    assert_eq!(body["concepts"][0]["concept"], "Tax Rounding");
    assert_eq!(body["adrs"][0]["adr_id"], "A_001");
    let specs = specs(&app, SAM, &project).await;
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0]["content"], "# Tax rounding");
    assert_eq!(specs[0]["created_by"], SAM);
    let concepts = concepts(&app, SAM, &project).await;
    assert_eq!(concepts.len(), 1);
    assert_eq!(concepts[0]["aliases"], json!(["rounding"]));
    assert_eq!(stored(&app, SAM).await[0]["spec"], SPEC_ID);
}

#[tokio::test]
async fn bulk_should_store_adrs_citing_unknown_specs_and_concepts_as_sent() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;

    let (status, _) = bulk(
        &app,
        SAM,
        &project,
        json!([with(
            adr("A_001", "accepted"),
            json!({ "spec": "not a spec id", "concepts": ["never defined", "ROUNDING"] })
        )]),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let a = &stored(&app, SAM).await[0];
    assert_eq!(a["spec"], "not a spec id");
    assert_eq!(a["concepts"], json!(["never defined", "ROUNDING"]));
}

#[tokio::test]
async fn bulk_should_merge_a_concept_into_the_existing_one_with_the_same_normalized_name() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put_concept(&app, &project, "Tax Rounding", json!(["rounding"])).await;

    let (status, body) = upload(
        &app,
        SAM,
        &project,
        json!({ "concepts": [concept("  tax   ROUNDING ", json!(["rounding", "half up"]))] }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["concepts"][0]["concept"], "Tax Rounding");
    let concepts = concepts(&app, SAM, &project).await;
    assert_eq!(concepts.len(), 1);
    assert_eq!(concepts[0]["aliases"], json!(["rounding", "half up"]));
}

#[tokio::test]
async fn bulk_with_a_concept_alias_owned_by_another_concept_should_409_alias_taken() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put_concept(&app, &project, "Rounding", json!([])).await;

    let (status, body) = upload(
        &app,
        SAM,
        &project,
        json!({
            "specs": [spec(SPEC_ID, "# Tax rounding")],
            "concepts": [concept("Tax Rounding", json!(["rounding"]))],
            "adrs": [citing_adr()],
        }),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "alias_taken");
    assert_eq!(body["error"]["details"]["key"], "rounding");
    assert_eq!(body["error"]["details"]["concept"], "Rounding");
    // Not transactional: the Specs written before the collision stay; the ADRs are not written.
    assert_eq!(specs(&app, SAM, &project).await.len(), 1);
    assert_eq!(concepts(&app, SAM, &project).await.len(), 1);
    assert!(stored(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn bulk_with_a_concept_name_that_is_another_concepts_alias_should_409_alias_taken() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put_concept(&app, &project, "Tax Rounding", json!(["rounding"])).await;

    let (status, body) = upload(
        &app,
        SAM,
        &project,
        json!({ "concepts": [concept("Rounding", json!([]))] }),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "alias_taken");
    assert_eq!(body["error"]["details"]["concept"], "Tax Rounding");
}

#[tokio::test]
async fn bulk_resent_unchanged_should_succeed_and_change_nothing() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let request = json!({
        "specs": [spec(SPEC_ID, "# Tax rounding")],
        "concepts": [concept("Tax Rounding", json!(["rounding"]))],
        "adrs": [citing_adr()],
    });
    upload(&app, SAM, &project, request.clone()).await;
    let first_concept = concepts(&app, SAM, &project).await[0].clone();
    let first_spec = specs(&app, SAM, &project).await[0].clone();

    let (status, _) = upload(&app, SAM, &project, request).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(specs(&app, SAM, &project).await, vec![first_spec]);
    assert_eq!(concepts(&app, SAM, &project).await, vec![first_concept]);
    assert_eq!(stored(&app, SAM).await.len(), 1);
}

#[tokio::test]
async fn bulk_should_overwrite_a_spec_with_the_same_spec_id() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    link(&app, KIM).await;
    upload(
        &app,
        SAM,
        &project,
        json!({ "specs": [spec(SPEC_ID, "Old")] }),
    )
    .await;

    let (status, _) = upload(
        &app,
        KIM,
        &project,
        json!({ "specs": [spec(SPEC_ID, "New")] }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let specs = specs(&app, SAM, &project).await;
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0]["content"], "New");
    assert_eq!(specs[0]["created_by"], SAM);
    assert!(specs[0]["updated_at"].as_str() > specs[0]["created_at"].as_str());
}

async fn assert_refused(request: Value, code: &str) {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let mut body = json!({
        "specs": [spec(SPEC_ID, "# Tax rounding")],
        "concepts": [concept("Tax Rounding", json!(["rounding"]))],
        "adrs": [citing_adr()],
    });
    for (key, value) in request.as_object().expect("object") {
        body[key] = value.clone();
    }

    let (status, response) = upload(&app, SAM, &project, body).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{response}");
    assert_eq!(response["error"]["code"], code, "{response}");
    assert_nothing_stored(&app, &project).await;
}

#[tokio::test]
async fn bulk_with_a_malformed_spec_id_should_422_and_write_nothing() {
    assert_refused(
        json!({ "specs": [spec(SPEC_ID, "ok"), spec("specs/tax.md", "ok")] }),
        "invalid_spec_id",
    )
    .await;
}

#[tokio::test]
async fn bulk_with_an_over_long_spec_title_should_422_and_write_nothing() {
    assert_refused(
        json!({ "specs": [with(spec(SPEC_ID, "ok"), json!({ "title": "t".repeat(501) }))] }),
        "invalid_spec_title",
    )
    .await;
}

#[tokio::test]
async fn bulk_with_empty_spec_content_should_422_and_write_nothing() {
    assert_refused(
        json!({ "specs": [spec(SPEC_ID, "")] }),
        "invalid_spec_content",
    )
    .await;
}

#[tokio::test]
async fn bulk_with_a_duplicate_spec_id_should_422_and_write_nothing() {
    assert_refused(
        json!({ "specs": [spec(SPEC_ID, "one"), spec(SPEC_ID, "two")] }),
        "invalid_body",
    )
    .await;
}

#[tokio::test]
async fn bulk_with_an_over_long_concept_name_should_422_and_write_nothing() {
    assert_refused(
        json!({ "concepts": [concept(&"c".repeat(101), json!([]))] }),
        "invalid_concept_name",
    )
    .await;
}

#[tokio::test]
async fn bulk_with_an_empty_alias_should_422_and_write_nothing() {
    assert_refused(
        json!({ "concepts": [concept("Tax Rounding", json!(["  "]))] }),
        "invalid_alias",
    )
    .await;
}

#[tokio::test]
async fn bulk_with_too_many_aliases_should_422_and_write_nothing() {
    let aliases: Vec<String> = (0..51).map(|i| format!("alias {i}")).collect();
    assert_refused(
        json!({ "concepts": [concept("Tax Rounding", json!(aliases))] }),
        "too_many_aliases",
    )
    .await;
}

#[tokio::test]
async fn bulk_with_two_concepts_of_the_same_normalized_name_should_422_and_write_nothing() {
    assert_refused(
        json!({ "concepts": [concept("Tax Rounding", json!([])), concept("tax  rounding", json!([]))] }),
        "invalid_body",
    )
    .await;
}

#[tokio::test]
async fn bulk_with_one_concepts_alias_naming_another_in_the_request_should_422_and_write_nothing() {
    assert_refused(
        json!({ "concepts": [concept("Tax Rounding", json!(["rounding"])), concept("Rounding", json!([]))] }),
        "invalid_body",
    )
    .await;
}

#[tokio::test]
async fn bulk_with_a_duplicate_adr_after_valid_specs_and_concepts_should_422_and_write_nothing() {
    assert_refused(
        json!({ "adrs": [citing_adr(), citing_adr()] }),
        "invalid_body",
    )
    .await;
}

async fn put_adr(app: &TestApp, project: &str, adr_id: &str, body: Value) -> (StatusCode, Value) {
    app.request(
        Method::PUT,
        &format!("/projects/{project}/adrs/{adr_id}"),
        Some(&token_for(SAM)),
        Some(body),
    )
    .await
}

#[tokio::test]
async fn accepted_adr_uploaded_with_an_unchecked_spec_should_stay_updatable_by_put() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    // A path-style spec (not a Spec ID) and a well-formed Spec ID the Project lacks.
    for (adr_id, spec) in [("A_001", "specs/tax.md"), ("A_002", SPEC_ID)] {
        let uploaded = with(
            adr(adr_id, "accepted"),
            json!({ "spec": spec, "concepts": [] }),
        );
        let (status, _) = bulk(&app, SAM, &project, json!([uploaded.clone()])).await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = put_adr(
            &app,
            &project,
            adr_id,
            with(uploaded, json!({ "rules": ["a new rule"] })),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["spec"], spec);
        assert_eq!(body["rules"], json!(["a new rule"]));
    }
}

#[tokio::test]
async fn concept_tags_uploaded_unchecked_should_pass_a_later_put_while_new_tags_are_checked() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    put_concept(&app, &project, "Tax Rounding", json!(["rounding"])).await;
    let uploaded = with(
        adr("A_001", "accepted"),
        json!({ "spec": null, "concepts": ["never defined", "ROUNDING"] }),
    );
    let (status, _) = bulk(&app, SAM, &project, json!([uploaded.clone()])).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = put_adr(
        &app,
        &project,
        "A_001",
        with(
            uploaded.clone(),
            json!({ "concepts": ["Never  Defined", "ROUNDING", "brand new"] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "unknown_concept");
    assert_eq!(body["error"]["details"]["unknown"], json!(["brand new"]));

    let (status, body) = put_adr(
        &app,
        &project,
        "A_001",
        with(uploaded, json!({ "rules": ["a new rule"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["concepts"], json!(["never defined", "Tax Rounding"]));
}

#[tokio::test]
async fn bulk_taking_a_stored_concept_past_fifty_aliases_should_422_and_write_nothing() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let fifty: Vec<String> = (0..50).map(|i| format!("alias {i}")).collect();
    put_concept(&app, &project, "Tax Rounding", json!(fifty)).await;
    let before = concepts(&app, SAM, &project).await;

    let (status, body) = upload(
        &app,
        SAM,
        &project,
        json!({
            "specs": [spec(SPEC_ID, "# Tax rounding")],
            "concepts": [
                concept("Storage", json!([])),
                concept("tax rounding", json!(["alias 0", "one too many"])),
            ],
            "adrs": [citing_adr()],
        }),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "too_many_aliases");
    assert!(specs(&app, SAM, &project).await.is_empty());
    assert_eq!(concepts(&app, SAM, &project).await, before);
    assert!(stored(&app, SAM).await.is_empty());
}

#[tokio::test]
async fn bulk_resending_a_concepts_existing_fifty_aliases_should_succeed() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    let fifty: Vec<String> = (0..50).map(|i| format!("alias {i}")).collect();
    put_concept(&app, &project, "Tax Rounding", json!(fifty)).await;

    let (status, body) = upload(
        &app,
        SAM,
        &project,
        json!({ "concepts": [concept("Tax Rounding", json!(fifty))] }),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn bulk_should_accept_several_one_mib_specs_in_one_request() {
    let app = TestApp::spawn().await;
    let project = linked_project(&app, SAM).await;
    // JSON-escaped, each Spec is 2 MiB: well past axum's default 2 MiB body limit in total.
    let content = "\"".repeat(1024 * 1024);
    let specs_sent: Vec<Value> = (1..=4)
        .map(|i| spec(&format!("3fa9c2d1_Spec_00{i}_big"), &content))
        .collect();

    let (status, body) = upload(&app, SAM, &project, json!({ "specs": specs_sent })).await;

    assert_eq!(status, StatusCode::OK, "{}", body["error"]);
    assert_eq!(specs(&app, SAM, &project).await.len(), 4);
}
