//! Route policy completeness (spec section 8: "a test fails if a route is missing").
//! Every route declared in app.rs must have a policy entry for the same method, and every
//! policy entry must correspond to a declared route.

use std::collections::BTreeSet;

use nirapad_server::authz::policy::RoutePolicy;

/// Extracts (method, path) pairs from the `.route(...)` declarations in app.rs.
fn declared_routes(src: &str) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    let parts: Vec<&str> = src.split(".route(").collect();
    for segment in parts.iter().skip(1) {
        // A declaration ends at the next layer, the next route, or the closing of the router.
        let body = segment.split(".layer(").next().unwrap_or(segment);
        let body = body.split(".route(").next().unwrap_or(body);
        let first = body.find('"').expect("route path literal");
        let rest = &body[first + 1..];
        let path = &rest[..rest.find('"').expect("closing quote")];
        for method in ["get", "post", "put", "delete", "patch"] {
            if body.contains(&format!("{method}(")) {
                out.insert((method.to_ascii_uppercase(), path.to_string()));
            }
        }
    }
    out
}

#[test]
fn every_declared_route_has_a_policy_entry() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/app.rs")).unwrap();
    let declared = declared_routes(&src);
    assert!(
        declared.len() >= 60,
        "expected a full route table, found {}",
        declared.len()
    );
    let missing: Vec<_> = declared
        .iter()
        .filter(|(m, p)| RoutePolicy::find(m, p).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "routes without a policy entry: {missing:?}"
    );
}

#[test]
fn every_policy_entry_is_a_declared_route() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/app.rs")).unwrap();
    let declared = declared_routes(&src);
    let stale: Vec<_> = RoutePolicy::all()
        .iter()
        .filter(|e| !declared.contains(&(e.method.to_string(), e.path.to_string())))
        .map(|e| format!("{} {}", e.method, e.path))
        .collect();
    assert!(stale.is_empty(), "policy entries with no route: {stale:?}");
}

#[test]
fn no_dispatch_route_exists() {
    // Shadow boundary (spec section 2.2): no route name may describe dispatch.
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/app.rs")).unwrap();
    for banned in ["dispatch", "sms", "push", "webhook", "broadcast"] {
        assert!(
            !src.to_ascii_lowercase()
                .contains(&format!("\"/v1/{banned}")),
            "{banned} route found"
        );
    }
}
