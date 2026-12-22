//! Parses an upload, validates each data row against its dataset schema, and stages the
//! accepted rows. Rejected rows are counted and never written to accepted data.

use std::collections::HashMap;

use nirapad_domain::ingest::{validate_row, ColumnSpec};

use super::csv::{parse, CsvError};
use super::store::{IngestStore, IngestStoreError, RejectedRow};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageSummary {
    pub accepted: usize,
    pub rejected: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageError {
    Csv(CsvError),
    NoHeader,
    Store(IngestStoreError),
}

pub async fn stage_csv(
    store: &dyn IngestStore,
    upload_id: i64,
    dataset_code: &str,
    schema_version: i32,
    text: &str,
    specs: &[ColumnSpec],
) -> Result<StageSummary, StageError> {
    let rows = parse(text).map_err(StageError::Csv)?;
    let (header, data) = rows.split_first().ok_or(StageError::NoHeader)?;
    let mut accepted = Vec::new();
    let mut rejected_rows: Vec<RejectedRow> = Vec::new();
    for (idx, values) in data.iter().enumerate() {
        let row_no = (idx + 1) as i32;
        let map: HashMap<String, String> =
            header.iter().cloned().zip(values.iter().cloned()).collect();
        // The raw row is kept as text for both outcomes, so a steward can see what was refused.
        let object: serde_json::Map<String, serde_json::Value> = header
            .iter()
            .zip(values.iter())
            .map(|(h, v)| (h.clone(), serde_json::Value::String(v.clone())))
            .collect();
        let payload = serde_json::Value::Object(object);
        match validate_row(specs, &map) {
            Ok(()) => {
                let object: serde_json::Map<String, serde_json::Value> = specs
                    .iter()
                    .filter_map(|s| {
                        map.get(s.name)
                            .map(|v| (s.name.to_string(), serde_json::Value::String(v.clone())))
                    })
                    .collect();
                accepted.push((row_no, serde_json::Value::Object(object)));
            }
            Err(errors) => rejected_rows.push(RejectedRow {
                row_no,
                payload,
                reasons: errors
                    .iter()
                    .map(|e| format!("{}:{:?}", e.field, e.reason))
                    .collect(),
            }),
        }
    }
    let accepted_count = accepted.len();
    let rejected_count = rejected_rows.len();
    store
        .stage_batch(
            upload_id,
            dataset_code,
            schema_version,
            accepted,
            rejected_rows,
        )
        .await
        .map_err(StageError::Store)?;
    Ok(StageSummary {
        accepted: accepted_count,
        rejected: rejected_count,
    })
}
