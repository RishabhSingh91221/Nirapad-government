//! Off-host anchors (spec 11.2). Each anchor is a signed checkpoint of one record. Copies kept
//! outside the database let verification detect a privileged attacker who rewrote the chain,
//! truncated it, or reordered anchors. A rewrite that recomputes every hash still changes the hash
//! at the anchored sequence, so it no longer matches.

use thiserror::Error;

use crate::chain::AuditRecord;
use crate::checkpoint::{verify_checkpoint_signature, Checkpoint};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AnchorError {
    #[error("anchor {last_id} has a bad signature")]
    BadSignature { last_id: u64 },
    #[error("anchor {last_id} is past the end of the chain: the chain was truncated")]
    Truncated { last_id: u64 },
    #[error("anchor {last_id} does not match the chain: history was rewritten")]
    Rewritten { last_id: u64 },
    #[error("anchors are not in strictly increasing order")]
    OutOfOrder,
}

/// Checks every anchor in order. Returns how many were verified.
pub fn verify_anchors(
    records: &[AuditRecord],
    anchors: &[Checkpoint],
    secret: &[u8],
) -> Result<usize, AnchorError> {
    let mut previous: Option<u64> = None;
    for anchor in anchors {
        if previous.is_some_and(|p| anchor.last_id <= p) {
            return Err(AnchorError::OutOfOrder);
        }
        previous = Some(anchor.last_id);
        verify_checkpoint_signature(anchor, secret).map_err(|_| AnchorError::BadSignature {
            last_id: anchor.last_id,
        })?;
        let record = records
            .iter()
            .find(|r| r.event.seq == anchor.last_id)
            .ok_or(AnchorError::Truncated {
                last_id: anchor.last_id,
            })?;
        if record.hash != anchor.chain_head {
            return Err(AnchorError::Rewritten {
                last_id: anchor.last_id,
            });
        }
    }
    Ok(anchors.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chain::{row_hash, AuditEvent, GENESIS_HASH};
    use crate::checkpoint::sign_checkpoint;

    const KEY: &[u8] = b"anchor-test-key";

    fn chain(n: u64) -> Vec<AuditRecord> {
        let mut out = Vec::new();
        let mut prev = GENESIS_HASH.to_string();
        for seq in 1..=n {
            let event = AuditEvent {
                seq,
                prev_hash: prev.clone(),
                actor: "system".into(),
                action: "test".into(),
                detail: format!("{{\"n\":{seq}}}"),
                correlation_id: "00000000-0000-4000-8000-000000000000".into(),
                occurred_at_unix: 1_800_000_000,
            };
            let hash = row_hash(&event);
            prev = hash.clone();
            out.push(AuditRecord { event, hash });
        }
        out
    }

    #[test]
    fn honest_chain_matches_its_anchors() {
        let records = chain(5);
        let anchors = vec![
            sign_checkpoint(2, &records[1].hash, KEY),
            sign_checkpoint(5, &records[4].hash, KEY),
        ];
        assert_eq!(verify_anchors(&records, &anchors, KEY), Ok(2));
    }

    #[test]
    fn rewriting_an_anchored_record_is_detected() {
        let mut records = chain(5);
        let anchors = vec![sign_checkpoint(3, &records[2].hash, KEY)];
        // The attacker edits seq 3 and recomputes its hash and every later hash.
        records[2].event.detail = "{\"n\":\"edited\"}".into();
        records[2].hash = row_hash(&records[2].event);
        for i in 3..records.len() {
            records[i].event.prev_hash = records[i - 1].hash.clone();
            records[i].hash = row_hash(&records[i].event);
        }
        assert_eq!(
            verify_anchors(&records, &anchors, KEY),
            Err(AnchorError::Rewritten { last_id: 3 })
        );
    }

    #[test]
    fn truncation_is_detected() {
        let records = chain(5);
        let anchors = vec![sign_checkpoint(5, &records[4].hash, KEY)];
        let truncated = &records[..3];
        assert_eq!(
            verify_anchors(truncated, &anchors, KEY),
            Err(AnchorError::Truncated { last_id: 5 })
        );
    }

    #[test]
    fn wrong_key_is_detected() {
        let records = chain(3);
        let anchors = vec![sign_checkpoint(3, &records[2].hash, b"someone-else")];
        assert_eq!(
            verify_anchors(&records, &anchors, KEY),
            Err(AnchorError::BadSignature { last_id: 3 })
        );
    }

    #[test]
    fn reordered_anchors_are_detected() {
        let records = chain(5);
        let anchors = vec![
            sign_checkpoint(4, &records[3].hash, KEY),
            sign_checkpoint(2, &records[1].hash, KEY),
        ];
        assert_eq!(
            verify_anchors(&records, &anchors, KEY),
            Err(AnchorError::OutOfOrder)
        );
    }
}
