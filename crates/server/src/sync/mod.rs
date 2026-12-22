//! Field sync (`POST /v1/sync/observations`) and mobile device registry
//! (`POST /v1/mobile/devices`).
//!
//! Idempotency: each observation carries a client id, unique per device. Replaying a client id
//! never creates a second row; the replay is reported back as a duplicate.

pub mod pg;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const MAX_BATCH: usize = 500;

#[derive(Debug, Error, PartialEq)]
pub enum SyncError {
    #[error("device not registered for this account")]
    UnknownDevice,
    #[error("unknown unit")]
    UnknownUnit,
    #[error("batch too large")]
    BatchTooLarge,
    #[error("invalid observation")]
    Invalid,
    #[error("store unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ObservationIn {
    pub client_id: String,
    pub unit_id: i64,
    /// Unix seconds on the device clock.
    pub observed_at: i64,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Accepted,
    Duplicate,
}

#[derive(Debug, Clone, Serialize)]
pub struct ItemResult {
    pub client_id: String,
    pub status: ItemStatus,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceRecord {
    pub id: i64,
    pub device_uuid: String,
    pub platform: String,
    pub app_version: String,
}

/// Checksum over the canonical JSON of the payload (serde_json maps are ordered).
pub fn payload_checksum(payload: &serde_json::Value) -> String {
    let canonical = serde_json::to_string(payload).unwrap_or_default();
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

pub fn validate_batch(batch: &[ObservationIn]) -> Result<(), SyncError> {
    if batch.is_empty() || batch.len() > MAX_BATCH {
        return Err(SyncError::BatchTooLarge);
    }
    for o in batch {
        if o.client_id.trim().is_empty() || o.client_id.len() > 128 {
            return Err(SyncError::Invalid);
        }
        if !o.payload.is_object() {
            return Err(SyncError::Invalid);
        }
    }
    Ok(())
}

pub fn validate_platform(p: &str) -> Result<(), SyncError> {
    match p {
        "android" | "ios" => Ok(()),
        _ => Err(SyncError::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn checksum_is_stable_for_equal_payloads() {
        let a = json!({"depth_cm": 40, "note": "x"});
        let b = json!({"note": "x", "depth_cm": 40});
        assert_eq!(payload_checksum(&a), payload_checksum(&b));
        assert_ne!(
            payload_checksum(&a),
            payload_checksum(&json!({"depth_cm": 41}))
        );
    }

    #[test]
    fn batch_limits_enforced() {
        assert_eq!(validate_batch(&[]), Err(SyncError::BatchTooLarge));
        let one = ObservationIn {
            client_id: "c".into(),
            unit_id: 1,
            observed_at: 0,
            payload: json!({}),
        };
        assert!(validate_batch(std::slice::from_ref(&one)).is_ok());
        let bad = ObservationIn {
            payload: json!([1]),
            ..one
        };
        assert_eq!(validate_batch(&[bad]), Err(SyncError::Invalid));
    }

    #[test]
    fn platform_allow_list() {
        assert!(validate_platform("android").is_ok());
        assert!(validate_platform("ios").is_ok());
        assert_eq!(validate_platform("web"), Err(SyncError::Invalid));
    }
}
