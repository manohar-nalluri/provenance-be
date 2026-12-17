mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, token_for};
use serde_json::{Value, json};

async fn link(app: &TestApp, email: &str, remote_url: &str) -> (StatusCode, Value) {
    app.request(
        Method::POST,
        "/projects/link",
        Some(&token_for(email)),
        Some(json!({ "remote_url": remote_url })),
    )
    .await
}

async fn list(app: &TestApp, email: &str) -> Vec<Value> {
    let (status, body) = app.get("/projects", Some(&token_for(email))).await;
    assert_eq!(status, StatusCode::OK);
    body.as_array().expect("array").clone()
}

async fn unlink(app: &TestApp, email: &str, project_id: &str) -> StatusCode {
    app.request(
        Method::DELETE,
        &format!("/projects/{project_id}/link"),
        Some(&token_for(email)),
        None,
    )
    .await
    .0
}

fn project_id(body: &Value) -> String {
    body["project"]["id"]
        .as_str()
        .expect("project id")
        .to_owned()
}

#[tokio::test]
async fn link_should_create_project_with_normalized_identifier() {
    let app = TestApp::spawn().await;

    let (status, body) = link(&app, "sam@example.com", "git@github.com:Acme/Widgets.git").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["project"]["identifier"], "github.com/acme/widgets");
    assert!(
        body["project"]["id"]
            .as_str()
            .is_some_and(|id| id.len() == 24)
    );
}

#[tokio::test]
async fn every_form_of_a_remote_url_should_resolve_to_one_project() {
    let app = TestApp::spawn().await;
    let forms = [
        "git@github.com:acme/widgets.git",
        "https://github.com/acme/widgets",
        "https://github.com/acme/widgets.git",
        "https://github.com/acme/widgets/",
        "https://GitHub.com/Acme/Widgets.git/",
        "ssh://git@github.com/acme/widgets.git",
        "ssh://git@github.com:22/acme/widgets.git",
        "https://user:secret@github.com/acme/widgets.git",
        "  git@github.com:acme/widgets  ",
    ];

    let mut ids = Vec::new();
    for form in forms {
        let (status, body) = link(&app, "sam@example.com", form).await;
        assert_eq!(status, StatusCode::OK, "{form}");
        assert_eq!(
            body["project"]["identifier"], "github.com/acme/widgets",
            "{form}"
        );
        ids.push(project_id(&body));
    }

    ids.dedup();
    assert_eq!(ids.len(), 1);
}

#[tokio::test]
async fn nested_group_paths_should_be_kept() {
    let app = TestApp::spawn().await;

    let (_, body) = link(&app, "sam@example.com", "git@gitlab.com:Group/Sub/Repo.git").await;

    assert_eq!(body["project"]["identifier"], "gitlab.com/group/sub/repo");
}

#[tokio::test]
async fn unrecognizable_remote_url_should_return_422() {
    let app = TestApp::spawn().await;

    for bad in [
        "",
        "not a url",
        "https://github.com",
        "https://github.com/onlyowner",
    ] {
        let (status, body) = link(&app, "sam@example.com", bad).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad:?}");
        assert_eq!(body["error"]["code"], "invalid_remote_url", "{bad:?}");
    }
}

#[tokio::test]
async fn link_without_remote_url_should_return_422_invalid_body() {
    let app = TestApp::spawn().await;

    let (status, body) = app
        .request(
            Method::POST,
            "/projects/link",
            Some(&token_for("sam@example.com")),
            Some(json!({})),
        )
        .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_body");
}

#[tokio::test]
async fn linking_twice_should_be_idempotent() {
    let app = TestApp::spawn().await;

    let (first_status, first) =
        link(&app, "sam@example.com", "https://github.com/acme/widgets").await;
    let (second_status, second) =
        link(&app, "sam@example.com", "https://github.com/acme/widgets").await;

    assert_eq!(first_status, StatusCode::OK);
    assert_eq!(second_status, StatusCode::OK);
    assert_eq!(project_id(&first), project_id(&second));
    assert_eq!(list(&app, "sam@example.com").await.len(), 1);
}

#[tokio::test]
async fn anyone_should_be_able_to_link_an_existing_project() {
    let app = TestApp::spawn().await;
    let (_, sam) = link(&app, "sam@example.com", "https://github.com/acme/widgets").await;

    let (status, kim) = link(&app, "kim@example.com", "git@github.com:acme/widgets.git").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(project_id(&sam), project_id(&kim));
}

#[tokio::test]
async fn list_should_return_only_the_callers_projects() {
    let app = TestApp::spawn().await;
    link(&app, "sam@example.com", "https://github.com/acme/widgets").await;
    link(&app, "kim@example.com", "https://github.com/acme/gadgets").await;

    let sams = list(&app, "sam@example.com").await;

    assert_eq!(sams.len(), 1);
    assert_eq!(sams[0]["identifier"], "github.com/acme/widgets");
}

#[tokio::test]
async fn links_should_belong_to_the_user_not_the_token() {
    let app = TestApp::spawn().await;
    link(&app, "sam@example.com", "https://github.com/acme/widgets").await;

    // A second, different token for the same email (as on another Mac).
    let other_mac = list(&app, "Sam@Example.com").await;

    assert_eq!(other_mac.len(), 1);
}

#[tokio::test]
async fn unlink_should_remove_the_project_from_the_list() {
    let app = TestApp::spawn().await;
    let (_, body) = link(&app, "sam@example.com", "https://github.com/acme/widgets").await;

    let status = unlink(&app, "sam@example.com", &project_id(&body)).await;

    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(list(&app, "sam@example.com").await.is_empty());
}

#[tokio::test]
async fn unlink_should_not_affect_other_users() {
    let app = TestApp::spawn().await;
    let (_, body) = link(&app, "sam@example.com", "https://github.com/acme/widgets").await;
    link(&app, "kim@example.com", "https://github.com/acme/widgets").await;

    unlink(&app, "sam@example.com", &project_id(&body)).await;

    assert_eq!(list(&app, "kim@example.com").await.len(), 1);
}

#[tokio::test]
async fn unlink_should_be_idempotent() {
    let app = TestApp::spawn().await;
    let (_, body) = link(&app, "sam@example.com", "https://github.com/acme/widgets").await;
    let id = project_id(&body);

    unlink(&app, "sam@example.com", &id).await;
    let again = unlink(&app, "sam@example.com", &id).await;
    let unknown = unlink(&app, "sam@example.com", "000000000000000000000000").await;
    let malformed = unlink(&app, "sam@example.com", "nonsense").await;

    assert_eq!(again, StatusCode::NO_CONTENT);
    assert_eq!(unknown, StatusCode::NO_CONTENT);
    assert_eq!(malformed, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn relinking_after_unlink_should_restore_the_project() {
    let app = TestApp::spawn().await;
    let (_, body) = link(&app, "sam@example.com", "https://github.com/acme/widgets").await;
    unlink(&app, "sam@example.com", &project_id(&body)).await;

    let (_, again) = link(&app, "sam@example.com", "https://github.com/acme/widgets").await;

    assert_eq!(project_id(&body), project_id(&again));
    assert_eq!(list(&app, "sam@example.com").await.len(), 1);
}

#[tokio::test]
async fn link_endpoints_should_require_a_token() {
    let app = TestApp::spawn().await;

    let (link_status, _) = app
        .request(
            Method::POST,
            "/projects/link",
            None,
            Some(json!({ "remote_url": "https://github.com/acme/widgets" })),
        )
        .await;
    let (unlink_status, _) = app
        .request(Method::DELETE, "/projects/abc/link", None, None)
        .await;

    assert_eq!(link_status, StatusCode::UNAUTHORIZED);
    assert_eq!(unlink_status, StatusCode::UNAUTHORIZED);
}

async fn put_ok(app: &TestApp, email: &str, path: &str, body: Value) {
    let (status, resp) = app
        .request(Method::PUT, path, Some(&token_for(email)), Some(body))
        .await;
    assert!(status.is_success(), "PUT {path}: {status} {resp}");
}

#[tokio::test]
async fn link_should_return_the_projects_adrs_specs_and_concepts() {
    let app = TestApp::spawn().await;
    let (_, body) = link(&app, "sam@example.com", "https://github.com/acme/widgets").await;
    let id = project_id(&body);
    let spec_id = "3fa9c2d1_Spec_004_tax-rounding";
    // Specs and Concepts first: ADRs may only cite ones that exist.
    put_ok(
        &app,
        "sam@example.com",
        &format!("/projects/{id}/specs/{spec_id}"),
        json!({ "title": "Tax rounding", "content": "# Tax rounding" }),
    )
    .await;
    put_ok(
        &app,
        "sam@example.com",
        &format!("/projects/{id}/concepts/Tax%20Rounding"),
        json!({ "aliases": ["rounding"] }),
    )
    .await;
    put_ok(
        &app,
        "sam@example.com",
        &format!("/projects/{id}/adrs/A1"),
        json!({
            "status": "pending",
            "title": "Round half to even",
            "problem_statement": "Totals drift.",
            "decisions_taken": "Use banker's rounding.",
            "alternate_decisions": "Round half up.",
            "consequences": "Matches the ledger.",
            "affects": [],
            "concepts": ["Tax Rounding"],
            "rules": [],
            "spec": spec_id,
        }),
    )
    .await;

    let (status, kim) = link(&app, "kim@example.com", "git@github.com:acme/widgets.git").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(kim["adrs"][0]["adr_id"], "A1");
    assert_eq!(kim["adrs"][0]["spec"], spec_id);
    assert_eq!(kim["specs"].as_array().expect("specs").len(), 1);
    assert_eq!(kim["specs"][0]["spec_id"], spec_id);
    assert_eq!(kim["specs"][0]["content"], "# Tax rounding");
    assert_eq!(kim["concepts"].as_array().expect("concepts").len(), 1);
    assert_eq!(kim["concepts"][0]["concept"], "Tax Rounding");
    assert_eq!(kim["concepts"][0]["aliases"], json!(["rounding"]));
}

#[tokio::test]
async fn linking_a_new_project_should_return_empty_specs_and_concepts() {
    let app = TestApp::spawn().await;

    let (_, body) = link(&app, "sam@example.com", "https://github.com/acme/widgets").await;

    assert_eq!(body["adrs"], json!([]));
    assert_eq!(body["specs"], json!([]));
    assert_eq!(body["concepts"], json!([]));
}
