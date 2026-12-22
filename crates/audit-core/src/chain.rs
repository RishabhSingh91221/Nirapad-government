//! Audit event, record, row hash, genesis, and chain verification.

use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::canonical::canonical_encode;

/// 64 zero hex characters — genesis previous hash.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Clone)]
pub struct AuditEvent {
    pub seq: u64,
    pub prev_hash: String,
    pub actor: String,
    pub action: String,
    /// Compact JSON with sorted keys (caller responsibility).
    pub detail: String,
    pub correlation_id: String,
    pub occurred_at_unix: i64,
}

#[derive(Debug, Clone)]
pub struct AuditRecord {
    pub event: AuditEvent,
    pub hash: String,
}

#[derive(Debug, Error, PartialEq)]
pub enum ChainError {
    #[error("sequence gap: expected {expected}, got {actual}")]
    Sequence { expected: u64, actual: u64 },
    #[error("prev_hash mismatch at seq {seq}")]
    PrevHash { seq: u64 },
    #[error("hash mismatch at seq {seq}")]
    HashMismatch { seq: u64 },
    #[error("empty chain")]
    Empty,
}

/// Compute the row hash for an event.
pub fn row_hash(event: &AuditEvent) -> String {
    let fields = [
        &event.seq.to_string(),
        &event.prev_hash,
        &event.actor,
        &event.action,
        &event.detail,
        &event.correlation_id,
        &event.occurred_at_unix.to_string(),
    ];
    let bytes = canonical_encode(&fields.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    let digest = Sha256::digest(&bytes);
    hex::encode(digest)
}

/// Verify an ordered chain of records. Returns Ok(()) or the first failing seq.
pub fn verify_chain(records: &[AuditRecord]) -> Result<(), ChainError> {
    if records.is_empty() {
        return Err(ChainError::Empty);
    }
    let mut expected_prev = GENESIS_HASH.to_string();

    for (idx, rec) in records.iter().enumerate() {
        let expected_seq = idx as u64 + 1;
        if rec.event.seq != expected_seq {
            return Err(ChainError::Sequence {
                expected: expected_seq,
                actual: rec.event.seq,
            });
        }
        if rec.event.prev_hash != expected_prev {
            return Err(ChainError::PrevHash { seq: rec.event.seq });
        }
        let computed = row_hash(&rec.event);
        if computed != rec.hash {
            return Err(ChainError::HashMismatch { seq: rec.event.seq });
        }
        expected_prev = rec.hash.clone();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_event(seq: u64, prev: &str) -> AuditEvent {
        AuditEvent {
            seq,
            prev_hash: prev.to_string(),
            actor: "user:1".into(),
            action: "test.action".into(),
            detail: r#"{"k":"v"}"#.into(),
            correlation_id: "00000000-0000-4000-8000-000000000001".into(),
            occurred_at_unix: 1_700_000_000,
        }
    }

    #[test]
    fn valid_chain() {
        let e1 = make_event(1, GENESIS_HASH);
        let h1 = row_hash(&e1);
        let e2 = make_event(2, &h1);
        let h2 = row_hash(&e2);
        let records = vec![
            AuditRecord {
                event: e1,
                hash: h1,
            },
            AuditRecord {
                event: e2,
                hash: h2,
            },
        ];
        assert!(verify_chain(&records).is_ok());
    }

    #[test]
    fn tamper_detected() {
        let e1 = make_event(1, GENESIS_HASH);
        let h1 = row_hash(&e1);
        let mut e2 = make_event(2, &h1);
        let h2 = row_hash(&e2);
        e2.detail = r#"{"k":"TAMPERED"}"#.into(); // content changed, hash not
        let records = vec![
            AuditRecord {
                event: e1,
                hash: h1,
            },
            AuditRecord {
                event: e2,
                hash: h2,
            },
        ];
        assert!(matches!(
            verify_chain(&records),
            Err(ChainError::HashMismatch { seq: 2 })
        ));
    }

    #[test]
    fn removal_detected() {
        let e1 = make_event(1, GENESIS_HASH);
        let h1 = row_hash(&e1);
        let e3 = make_event(3, &h1); // seq jumped
        let h3 = row_hash(&e3);
        let records = vec![
            AuditRecord {
                event: e1,
                hash: h1,
            },
            AuditRecord {
                event: e3,
                hash: h3,
            },
        ];
        assert!(matches!(
            verify_chain(&records),
            Err(ChainError::Sequence {
                expected: 2,
                actual: 3
            })
        ));
    }

    #[test]
    fn reorder_detected() {
        let e1 = make_event(1, GENESIS_HASH);
        let h1 = row_hash(&e1);
        let e2 = make_event(2, &h1);
        let h2 = row_hash(&e2);
        // Present in wrong order
        let records = vec![
            AuditRecord {
                event: e2.clone(),
                hash: h2.clone(),
            },
            AuditRecord {
                event: e1,
                hash: h1,
            },
        ];
        assert!(matches!(
            verify_chain(&records),
            Err(ChainError::Sequence {
                expected: 1,
                actual: 2
            })
        ));
    }
}
