//! The route-policy and architecture subsystem counts must equal the numbers recorded in
//! docs/GAP-MEASURE.md. If a route or catalogue entry changes without updating that record, this
//! test fails.

use std::collections::{BTreeMap, BTreeSet};

use nirapad_server::authz::policy::RoutePolicy;
use nirapad_server::subsystems::SubsystemRegistry;

const RECORD: &str = include_str!("../../../docs/GAP-MEASURE.md");
const TRACE: &str = include_str!("../../../docs/V8-TRACE.md");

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

#[test]
fn catalogue_names_match_the_v8_status_table() {
    let mut in_section = false;
    let documented: BTreeSet<_> = TRACE
        .lines()
        .filter_map(|line| {
            if line.starts_with("## ") {
                in_section = line.starts_with("## 4. Status table");
                return None;
            }
            if !in_section || !line.starts_with('|') {
                return None;
            }
            let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
            if cells.len() != 4 || cells[0] == "#" || cells[0].starts_with('-') {
                return None;
            }
            Some(
                cells[1]
                    .split_once(" / ")
                    .map_or(cells[1], |(name, _)| name)
                    .to_string(),
            )
        })
        .collect();
    let registered: BTreeSet<_> = nirapad_server::subsystems::SubsystemRegistry::all()
        .iter()
        .map(|id| id.as_str().to_string())
        .collect();
    assert_eq!(registered, documented);
}
