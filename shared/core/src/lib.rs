//! Shared mobile core. No network. No panics across UniFFI boundary.
//! Used by Android and iOS Field apps for offline queue, sync batches, validation.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Canonical JSON checksum (hex). Parity with server.
pub fn payload_checksum_hex(json: &str) -> String {
    let digest = Sha256::digest(json.as_bytes());
    hex::encode(digest)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QueueState {
    Pending,
    InFlight,
    Accepted,
    Duplicate,
    Conflict,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueEntry {
    pub idempotency_key: String,
    pub payload_json: String,
    pub checksum: String,
    pub state: QueueState,
}

impl QueueEntry {
    pub fn new(idempotency_key: &str, payload_json: &str) -> Self {
        Self {
            idempotency_key: idempotency_key.into(),
            checksum: payload_checksum_hex(payload_json),
            payload_json: payload_json.into(),
            state: QueueState::Pending,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBatchRequest {
    pub device_uuid: String,
    pub items: Vec<SyncItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncItem {
    pub client_id: String,
    pub payload_json: String,
    pub checksum: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBatchResult {
    pub results: Vec<SyncItemResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncItemResult {
    pub client_id: String,
    pub status: QueueState,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Error, PartialEq)]
pub enum CoreError {
    #[error("invalid json")]
    InvalidJson,
    #[error("checksum mismatch")]
    ChecksumMismatch,
    #[error("empty batch")]
    EmptyBatch,
}

/// Build a sync batch request from pending queue entries.
pub fn build_sync_batch(device_uuid: &str, entries: &[QueueEntry]) -> Result<String, CoreError> {
    let pending: Vec<&QueueEntry> = entries
        .iter()
        .filter(|entry| entry.state == QueueState::Pending)
        .collect();
    if pending.is_empty() {
        return Err(CoreError::EmptyBatch);
    }
    let mut items = Vec::with_capacity(pending.len());
    for entry in pending {
        if payload_checksum_hex(&entry.payload_json) != entry.checksum {
            return Err(CoreError::ChecksumMismatch);
        }
        serde_json::from_str::<serde_json::Value>(&entry.payload_json)
            .map_err(|_| CoreError::InvalidJson)?;
        items.push(SyncItem {
            client_id: entry.idempotency_key.clone(),
            payload_json: entry.payload_json.clone(),
            checksum: entry.checksum.clone(),
        });
    }
    let req = SyncBatchRequest {
        device_uuid: device_uuid.into(),
        items,
    };
    serde_json::to_string(&req).map_err(|_| CoreError::InvalidJson)
}

/// Parse per-item sync results and return updated states.
pub fn parse_sync_result(json: &str) -> Result<SyncBatchResult, CoreError> {
    serde_json::from_str(json).map_err(|_| CoreError::InvalidJson)
}

/// Validate observation payload has required fields (mirrors server ingest rules lightly).
pub fn validate_observation(payload_json: &str) -> Result<(), Vec<String>> {
    let v: serde_json::Value =
        serde_json::from_str(payload_json).map_err(|_| vec!["invalid_json".into()])?;
    let mut errors = Vec::new();
    for key in ["unit_id", "observed_at", "category"] {
        if v.get(key).is_none() {
            errors.push(format!("missing_{key}"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Apply server results back onto local queue entries (by idempotency key).
pub fn apply_sync_results(entries: &mut [QueueEntry], result: &SyncBatchResult) {
    for item in &result.results {
        if let Some(entry) = entries
            .iter_mut()
            .find(|e| e.idempotency_key == item.client_id)
        {
            if entry.state == QueueState::Pending || entry.state == QueueState::InFlight {
                if matches!(
                    &item.status,
                    QueueState::Accepted
                        | QueueState::Duplicate
                        | QueueState::Conflict
                        | QueueState::Rejected
                ) {
                    entry.state = item.status.clone();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_stable() {
        let a = payload_checksum_hex(r#"{"a":1}"#);
        let b = payload_checksum_hex(r#"{"a":1}"#);
        assert_eq!(a, b);
        assert_eq!(a.len(), 64);
    }

    #[test]
    fn queue_and_batch_round_trip() {
        let e = QueueEntry::new(
            "c1",
            r#"{"unit_id":1,"observed_at":100,"category":"water"}"#,
        );
        assert_eq!(e.state, QueueState::Pending);
        let batch = build_sync_batch("device-1", std::slice::from_ref(&e)).unwrap();
        assert!(batch.contains("device-1"));
        assert!(batch.contains("c1"));

        let result_json = r#"{"results":[{"client_id":"c1","status":"accepted"}]}"#;
        let result = parse_sync_result(result_json).unwrap();
        let mut entries = vec![e];
        apply_sync_results(&mut entries, &result);
        assert_eq!(entries[0].state, QueueState::Accepted);
    }

    #[test]
    fn validate_observation_missing() {
        let err = validate_observation(r#"{"unit_id":1}"#).unwrap_err();
        assert!(err.iter().any(|e| e.contains("observed_at")));
    }

    #[test]
    fn validate_observation_ok() {
        assert!(
            validate_observation(r#"{"unit_id":1,"observed_at":100,"category":"flood"}"#).is_ok()
        );
    }

    #[test]
    fn empty_batch_refused() {
        assert_eq!(
            build_sync_batch("d", &[]).unwrap_err(),
            CoreError::EmptyBatch
        );
    }
}
