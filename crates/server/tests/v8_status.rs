//! Item 15 (reply C): the v8 status table in docs/V8-TRACE.md. Every subsystem row has status
//! Partial or Complete. A Complete row must name an existing test function as
//! `path/from/repo/root.rs::fn_name`; the test fails if the file or the function is missing.

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Row {
    subsystem: String,
    status: String,
    proof: String,
}

/// Rows of the table under "## 4. Status table": "| # | Subsystem | Status | Proving test |".
fn status_rows() -> Vec<Row> {
    let text = std::fs::read_to_string(repo_root().join("docs/V8-TRACE.md")).expect("V8-TRACE.md");
    let mut in_section = false;
    let mut rows = Vec::new();
    for line in text.lines() {
        if line.starts_with("## ") {
            in_section = line.starts_with("## 4. Status table");
            continue;
        }
        if !in_section || !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() != 4 || cells[0] == "#" || cells[0].starts_with('-') {
            continue;
        }
        rows.push(Row {
            subsystem: cells[1].to_string(),
            status: cells[2].to_string(),
            proof: cells[3].to_string(),
        });
    }
    rows
}

/// Returns an error message when a Complete row's proof does not name an existing test.
fn check_proof(row: &Row) -> Result<(), String> {
    let (file, func) = row.proof.split_once("::").ok_or_else(|| {
        format!(
            "{}: Complete needs path::fn, found '{}'",
            row.subsystem, row.proof
        )
    })?;
    let path = repo_root().join(file.trim().trim_matches('`'));
    let source = std::fs::read_to_string(&path).map_err(|_| {
        format!(
            "{}: proof file {} does not exist",
            row.subsystem,
            path.display()
        )
    })?;
    let needle = format!("fn {}(", func.trim().trim_matches('`'));
    if source.contains(&needle) {
        Ok(())
    } else {
        Err(format!("{}: {} has no {needle}", row.subsystem, file))
    }
}

#[test]
fn every_subsystem_has_a_partial_or_complete_row() {
    let rows = status_rows();
    assert_eq!(rows.len(), 19, "the v8 table has 19 subsystems");
    for row in &rows {
        assert!(
            row.status == "Partial" || row.status == "Complete",
            "{}: status must be Partial or Complete, found '{}'",
            row.subsystem,
            row.status
        );
    }
}

#[test]
fn every_complete_row_names_an_existing_test() {
    for row in status_rows().iter().filter(|r| r.status == "Complete") {
        check_proof(row).unwrap_or_else(|e| panic!("{e}"));
    }
}

#[test]
fn a_complete_row_naming_a_missing_test_is_refused() {
    let row = Row {
        subsystem: "PROBE".into(),
        status: "Complete".into(),
        proof: "crates/server/tests/v8_status.rs::no_such_test_anywhere".into(),
    };
    assert!(check_proof(&row).is_err());
}
