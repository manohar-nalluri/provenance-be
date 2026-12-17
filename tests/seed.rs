mod common;

use axum::http::StatusCode;
use common::{TestApp, token_for};
use mongodb::Database;
use provenance_be::{
    concepts::normalize,
    db,
    seed::{self, SeedError, SeedReport},
    specs::is_valid_spec_id,
};

const SAM: &str = "sam@example.com";
const IDENTIFIER: &str = "example.com/acme/payments";

async fn connect(app: &TestApp) -> Database {
    db::connect(&app.config().mongo_uri, &app.config().mongo_db)
        .await
        .expect("connect")
}

async fn sync_as(app: &TestApp, email: &str) -> serde_json::Value {
    let (status, body) = app.get("/sync", Some(&token_for(email))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

fn adr_ids(body: &serde_json::Value) -> Vec<String> {
    let mut ids: Vec<String> = body["adrs"]
        .as_array()
        .expect("adrs")
        .iter()
        .map(|adr| adr["adr_id"].as_str().expect("adr_id").to_owned())
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn seed_creates_linked_project_with_adrs_specs_concepts() {
    let app = TestApp::spawn().await;
    let database = connect(&app).await;

    let report = seed::run(&database, SAM, IDENTIFIER).await.expect("seed");

    assert_eq!(
        report,
        SeedReport {
            adrs: 4,
            specs: 3,
            concepts: 6
        }
    );
    let body = sync_as(&app, SAM).await;
    assert_eq!(
        adr_ids(&body),
        ["Sam_ADR_001", "Sam_ADR_002", "Sam_ADR_003", "Sam_ADR_004"]
    );
    assert_eq!(body["specs"].as_array().expect("specs").len(), 3);
    assert_eq!(body["concepts"].as_array().expect("concepts").len(), 6);
}

#[tokio::test]
async fn seed_data_has_the_conflict_shapes_the_app_needs() {
    let app = TestApp::spawn().await;
    let database = connect(&app).await;
    seed::run(&database, SAM, IDENTIFIER).await.expect("seed");

    let body = sync_as(&app, SAM).await;
    let adrs = body["adrs"].as_array().expect("adrs");
    let find = |id: &str| {
        adrs.iter()
            .find(|adr| adr["adr_id"] == id)
            .expect("seeded adr")
    };
    assert_eq!(find("Sam_ADR_002")["status"], "accepted");
    assert_eq!(find("Sam_ADR_003")["affects"][0], "src/payments/");
    assert_eq!(
        find("Sam_ADR_003")["rules"][0],
        "retries use exponential backoff"
    );
    assert_eq!(find("Sam_ADR_004")["affects"][0], "src/reports/");
    for adr in adrs {
        assert_eq!(adr["created_by"], "seed@example.com");
        assert_eq!(adr["updated_by"], "seed@example.com");
        assert!(
            adr["rule_checks"]
                .as_array()
                .expect("rule_checks")
                .is_empty()
        );
    }
}

#[tokio::test]
async fn seed_cites_only_existing_specs_and_concepts() {
    let app = TestApp::spawn().await;
    let database = connect(&app).await;
    seed::run(&database, SAM, IDENTIFIER).await.expect("seed");

    let body = sync_as(&app, SAM).await;
    let spec_ids: Vec<&str> = body["specs"]
        .as_array()
        .expect("specs")
        .iter()
        .map(|spec| spec["spec_id"].as_str().expect("spec_id"))
        .collect();
    assert!(spec_ids.iter().all(|id| is_valid_spec_id(id)));
    let concept_keys: Vec<String> = body["concepts"]
        .as_array()
        .expect("concepts")
        .iter()
        .map(|concept| normalize(concept["concept"].as_str().expect("concept")))
        .collect();
    for adr in body["adrs"].as_array().expect("adrs") {
        if let Some(spec) = adr["spec"].as_str() {
            assert!(spec_ids.contains(&spec), "unknown spec {spec}");
        }
        for concept in adr["concepts"].as_array().expect("concepts") {
            let key = normalize(concept.as_str().expect("concept"));
            assert!(concept_keys.contains(&key), "unknown concept {key}");
        }
    }
}

#[tokio::test]
async fn seed_twice_does_not_duplicate() {
    let app = TestApp::spawn().await;
    let database = connect(&app).await;

    seed::run(&database, SAM, IDENTIFIER).await.expect("first");
    let second = seed::run(&database, SAM, IDENTIFIER).await.expect("second");

    assert_eq!(second.adrs, 4);
    let body = sync_as(&app, SAM).await;
    assert_eq!(body["adrs"].as_array().expect("adrs").len(), 4);
    assert_eq!(body["specs"].as_array().expect("specs").len(), 3);
    assert_eq!(body["concepts"].as_array().expect("concepts").len(), 6);
}

#[tokio::test]
async fn seed_rejects_empty_email() {
    let app = TestApp::spawn().await;
    let database = connect(&app).await;

    for email in ["", "   ", "not-an-email"] {
        let result = seed::run(&database, email, IDENTIFIER).await;
        assert!(
            matches!(result, Err(SeedError::InvalidEmail)),
            "{email:?}: {result:?}"
        );
    }
}

#[tokio::test]
async fn seed_rejects_empty_project_identifier() {
    let app = TestApp::spawn().await;
    let database = connect(&app).await;

    let result = seed::run(&database, SAM, "  ").await;

    assert!(matches!(result, Err(SeedError::InvalidProjectIdentifier)));
}

#[tokio::test]
async fn seed_leaves_other_users_unlinked() {
    let app = TestApp::spawn().await;
    let database = connect(&app).await;
    seed::run(&database, SAM, IDENTIFIER).await.expect("seed");

    let body = sync_as(&app, "kim@example.com").await;

    assert!(body["adrs"].as_array().expect("adrs").is_empty());
}

#[test]
fn local_mongo_uris_are_recognised() {
    for uri in [
        "mongodb://localhost:27017/?replicaSet=rs0&directConnection=true",
        "mongodb://127.0.0.1:27017",
        "mongodb://[::1]:27017/db",
        "mongodb://user:pass@localhost/db?replicaSet=rs0",
        "mongodb://localhost:27017,127.0.0.1:27018/?replicaSet=rs0",
        "mongodb://user:p%40ss@LOCALHOST",
    ] {
        assert!(seed::is_local_mongo_uri(uri), "{uri}");
    }
}

#[test]
fn non_local_mongo_uris_are_refused() {
    for uri in [
        "mongodb://localhost:27017,db.example.com:27017/?replicaSet=rs0",
        "mongodb://db.example.com:27017",
        "mongodb://user@localhost.example.com",
        "mongodb+srv://localhost/db",
        "mongodb+srv://cluster0.example.mongodb.net",
        "mongodb://",
        "mongodb://user:pass@/db",
        "not a uri",
        "",
    ] {
        assert!(!seed::is_local_mongo_uri(uri), "{uri}");
    }
}
