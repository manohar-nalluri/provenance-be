//! Fails when the generated OpenAPI document differs from the committed `openapi.json`.
//! Regenerate with: `cargo run --bin gen-openapi`

use serde_json::Value;

#[test]
fn generated_openapi_should_match_committed_snapshot() {
    let generated: Value = serde_json::to_value(provenance_be::app::openapi()).expect("serialize");
    let committed: Value = serde_json::from_str(include_str!("../openapi.json"))
        .expect("openapi.json must be valid JSON");

    assert_eq!(
        generated, committed,
        "openapi.json is stale; regenerate it with `cargo run --bin gen-openapi`"
    );
}

#[test]
fn openapi_should_declare_bearer_security_scheme() {
    let spec: Value = serde_json::to_value(provenance_be::app::openapi()).expect("serialize");

    let scheme = &spec["components"]["securitySchemes"]["google_id_token"];
    assert_eq!(scheme["type"], "http");
    assert_eq!(scheme["scheme"], "bearer");
}

#[test]
fn openapi_should_document_shared_error_body() {
    let spec: Value = serde_json::to_value(provenance_be::app::openapi()).expect("serialize");

    assert!(spec["components"]["schemas"]["ErrorResponse"].is_object());
}

#[test]
fn openapi_should_describe_the_spec_endpoints() {
    let spec: Value = serde_json::to_value(provenance_be::app::openapi()).expect("serialize");

    let one = &spec["paths"]["/projects/{project}/specs/{spec_id}"];
    assert!(one["put"]["responses"]["409"].is_object());
    assert!(one["get"].is_object());
    assert!(spec["paths"]["/projects/{project}/specs"]["get"].is_object());
    assert!(spec["components"]["schemas"]["SpecView"].is_object());
}

#[test]
fn openapi_should_describe_specs_and_concepts_in_sync_and_link_responses() {
    let spec: Value = serde_json::to_value(provenance_be::app::openapi()).expect("serialize");
    let schemas = &spec["components"]["schemas"];

    for response in ["SyncResponse", "LinkResponse"] {
        let props = &schemas[response]["properties"];
        assert!(props["specs"].is_object(), "{response} lacks specs");
        assert!(props["concepts"].is_object(), "{response} lacks concepts");
    }
}
