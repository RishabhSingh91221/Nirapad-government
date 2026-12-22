//! docs/openapi.json is generated from ROUTE_POLICY (spec 8, G43). A route added without
//! regenerating the file fails here. To regenerate:
//!     NIRAPAD_WRITE_OPENAPI=1 cargo test -p nirapad-server --test openapi_contract

use std::collections::BTreeSet;

use nirapad_server::authz::policy::{RoutePolicy, StepUp};
use nirapad_server::openapi;

fn generated() -> String {
    serde_json::to_string_pretty(&openapi::build(RoutePolicy::all())).unwrap() + "\n"
}

/// `:id` to `{id}`, as the document writes path parameters.
fn as_openapi(path: &str) -> String {
    path.split('/')
        .map(|s| match s.strip_prefix(':') {
            Some(name) => format!("{{{name}}}"),
            None => s.to_string(),
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[test]
fn checked_in_document_matches_the_route_policy() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/openapi.json");
    let text = generated();
    if std::env::var("NIRAPAD_WRITE_OPENAPI").is_ok() {
        std::fs::write(path, &text).expect("write docs/openapi.json");
    }
    let checked_in = std::fs::read_to_string(path)
        .expect("docs/openapi.json is missing; run with NIRAPAD_WRITE_OPENAPI=1");
    assert!(
        checked_in == text,
        "docs/openapi.json is out of date with ROUTE_POLICY; run with NIRAPAD_WRITE_OPENAPI=1"
    );
}

#[test]
fn every_operation_id_is_unique() {
    let mut seen = BTreeSet::new();
    for e in RoutePolicy::all() {
        let id = openapi::operation_id(e.method, e.path);
        assert!(seen.insert(id.clone()), "duplicate operation id {id}");
    }
}

#[test]
fn every_policy_entry_is_an_operation_with_its_roles_and_step_up() {
    let doc = openapi::build(RoutePolicy::all());
    let mut operations = 0;
    for e in RoutePolicy::all() {
        let op = &doc["paths"][as_openapi(e.path)][e.method.to_ascii_lowercase()];
        assert!(op.is_object(), "{} {} is in the document", e.method, e.path);
        operations += 1;
        let roles: Vec<&str> = e.roles.iter().map(|r| r.as_str()).collect();
        assert_eq!(
            op["x-required-roles"],
            serde_json::json!(roles),
            "{} {}",
            e.method,
            e.path
        );
        let step = match e.step_up {
            StepUp::None => "none",
            StepUp::Required => "required",
        };
        assert_eq!(
            op["x-step-up"],
            serde_json::json!(step),
            "{} {}",
            e.method,
            e.path
        );
    }
    let listed: usize = doc["paths"]
        .as_object()
        .unwrap()
        .values()
        .map(|item| item.as_object().unwrap().len())
        .sum();
    assert_eq!(
        listed, operations,
        "no operation is listed twice or left out"
    );
}

#[test]
fn path_parameters_are_declared_on_their_operation() {
    let doc = openapi::build(RoutePolicy::all());
    let op = &doc["paths"]["/v1/reports/publications/{id}/geojson"]["get"];
    assert_eq!(op["parameters"][0]["name"], serde_json::json!("id"));
    assert_eq!(op["parameters"][0]["in"], serde_json::json!("path"));
    assert_eq!(op["parameters"][0]["required"], serde_json::json!(true));
}
