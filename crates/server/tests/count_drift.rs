//! Item 14 (reply C, A5 and A6): the route-policy entry count and the subsystem catalogue count
//! must equal the numbers recorded in docs/GAP-MEASURE.md. If a route or a catalogue entry is
//! added or removed without updating that record, this test fails.

use std::collections::BTreeMap;

use nirapad_server::authz::policy::RoutePolicy;
use nirapad_server::subsystems::SubsystemRegistry;

const RECORD: &str = include_str!("../../../docs/GAP-MEASURE.md");

/// Reads "- key: <number>" lines from the "Counts" section of GAP-MEASURE.md.
fn recorded_counts() -> BTreeMap<String, usize> {
    let mut in_section = false;
    let mut out = BTreeMap::new();
    for line in RECORD.lines() {
        if line.starts_with("## ") {
            in_section = line.trim() == "## Counts";
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some(rest) = line.strip_prefix("- ") {
            if let Some((key, value)) = rest.split_once(':') {
                if let Ok(n) = value.trim().parse::<usize>() {
                    out.insert(key.trim().to_string(), n);
                }
            }
        }
    }
    out
}

#[test]
fn route_and_catalogue_counts_match_the_gap_measure_record() {
    let recorded = recorded_counts();
    let routes = RoutePolicy::all().len();
    let catalogue = SubsystemRegistry::count();
    assert_eq!(
        recorded.get("route_policy_entries").copied(),
        Some(routes),
        "GAP-MEASURE.md Counts says route_policy_entries, the code has {routes}"
    );
    assert_eq!(
        recorded.get("catalogue_subsystems").copied(),
        Some(catalogue),
        "GAP-MEASURE.md Counts says catalogue_subsystems, the code has {catalogue}"
    );
}

#[test]
fn the_record_has_both_counts() {
    let recorded = recorded_counts();
    assert!(recorded.contains_key("route_policy_entries"));
    assert!(recorded.contains_key("catalogue_subsystems"));
}
