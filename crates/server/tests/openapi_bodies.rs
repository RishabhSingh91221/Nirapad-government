//! Reply 6, item 2: request and response schemas for the publication, change, kill switch, source
//! and metadata routes. The schemas come from the handler types, so these tests check the wiring:
//! every mapped route exists in ROUTE_POLICY, every reference resolves, and the request bodies
//! are declared on the operations that take them.

use nirapad_server::authz::policy::RoutePolicy;
use nirapad_server::openapi::{build, component_schemas, typed_bodies};
use serde_json::Value;

fn all_refs(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (k, child) in map {
                if k == "$ref" {
                    if let Some(s) = child.as_str() {
                        out.push(s.to_string());
                    }
                } else {
                    all_refs(child, out);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|c| all_refs(c, out)),
        _ => {}
    }
}

#[test]
fn every_reference_in_the_document_resolves_to_a_component() {
    let doc = build(RoutePolicy::all());
    let mut refs = Vec::new();
    all_refs(&doc, &mut refs);
    assert!(!refs.is_empty(), "typed bodies are referenced");
    let schemas = component_schemas();
    for r in refs {
        let name = r
            .strip_prefix("#/components/schemas/")
            .unwrap_or_else(|| panic!("unexpected reference {r}"));
        assert!(schemas.contains_key(name), "{name} is not a component");
    }
}

#[test]
fn every_typed_route_is_a_route_in_the_policy_table() {
    let typed = [
        ("POST", "/v1/reports/publications"),
        ("GET", "/v1/reports/publications/:id"),
        ("POST", "/v1/reports/publications/:id/publish"),
        ("POST", "/v1/changes"),
        ("GET", "/v1/changes/:id"),
        ("POST", "/v1/changes/:id/schedule"),
        ("POST", "/v1/changes/:id/verify"),
        ("POST", "/v1/changes/:id/approve"),
        ("POST", "/v1/changes/:id/reject"),
        ("POST", "/v1/changes/:id/apply"),
        ("POST", "/v1/changes/:id/rollback"),
        ("GET", "/v1/killswitch"),
        ("POST", "/v1/killswitch"),
        ("POST", "/v1/killswitch/:id/lift"),
        ("GET", "/v1/sources"),
        ("POST", "/v1/sources"),
        ("POST", "/v1/sources/:id/outcome"),
        ("POST", "/v1/sources/:id/license"),
        ("POST", "/v1/uploads"),
        ("POST", "/v1/uploads/:id/publish"),
        ("POST", "/v1/uploads/:id/review"),
        ("GET", "/v1/uploads/:id/reviews"),
        ("GET", "/v1/datasets/:code/versions/:version/lineage"),
        ("GET", "/v1/ontology/terms"),
        ("POST", "/v1/ontology/terms"),
        ("GET", "/v1/datasets/dependencies"),
        ("POST", "/v1/datasets/dependencies"),
        ("GET", "/v1/datasets/:code/active-version"),
        ("POST", "/v1/datasets/:code/active-version"),
    ];
    for (method, path) in typed {
        assert!(
            RoutePolicy::find(method, path).is_some(),
            "{method} {path} is typed but not in ROUTE_POLICY"
        );
        let (_, response) = typed_bodies(method, path);
        assert!(
            response.is_some(),
            "{method} {path} needs a response schema"
        );
    }
}

#[test]
fn operations_that_take_a_body_declare_a_request_body() {
    let doc = build(RoutePolicy::all());
    let cases = [
        ("/v1/reports/publications", "post"),
        ("/v1/changes", "post"),
        ("/v1/changes/{id}/schedule", "post"),
        ("/v1/changes/{id}/verify", "post"),
        ("/v1/killswitch", "post"),
        ("/v1/sources", "post"),
        ("/v1/sources/{id}/outcome", "post"),
        ("/v1/sources/{id}/license", "post"),
        ("/v1/uploads", "post"),
        ("/v1/uploads/{id}/publish", "post"),
        ("/v1/uploads/{id}/review", "post"),
        ("/v1/ontology/terms", "post"),
        ("/v1/datasets/dependencies", "post"),
        ("/v1/datasets/{code}/active-version", "post"),
    ];
    for (path, method) in cases {
        let op = &doc["paths"][path][method];
        assert!(
            op["requestBody"].is_object(),
            "{method} {path} declares its body"
        );
    }
    // Lifecycle actions take no body, so none is declared.
    assert!(doc["paths"]["/v1/changes/{id}/approve"]["post"]["requestBody"].is_null());
}

#[test]
fn a_summary_schema_lists_every_field_the_handler_sends() {
    let schemas = component_schemas();
    let summary = &schemas["PublicationSummary"]["properties"];
    for field in [
        "id",
        "status",
        "created_by",
        "published_by",
        "dataset_code",
        "version_no",
        "threshold",
        "classification",
        "units",
        "primary_suppressed",
        "complementary_suppressed",
        "caveat_lines",
        "mode",
    ] {
        assert!(
            summary.get(field).is_some(),
            "PublicationSummary has {field}"
        );
    }
    let change = &schemas["ChangeView"]["properties"];
    for field in [
        "id",
        "requester",
        "risk",
        "state",
        "approvers",
        "expires_at",
        "scheduled_at",
        "last_verify_ok",
        "history",
    ] {
        assert!(change.get(field).is_some(), "ChangeView has {field}");
    }
}
