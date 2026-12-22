//! Signed audit checkpoints for the off-host anchor (spec 11.2).
//!
//! A checkpoint is HMAC-SHA256 over `"{last_id}:{chain_head}"` with a key held only in secrets.
//! HMAC is used because a plain hash of secret||payload would allow length extension: an attacker
//! could append to a signed payload without the key. The secret is never logged or returned.

use hmac::{Hmac, Mac};
use sha2::Sha256;
use thiserror::Error;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone)]
pub struct Checkpoint {
    pub last_id: u64,
    pub chain_head: String,
    /// HMAC-SHA256 over `"{last_id}:{chain_head}"`.
    pub signature: Vec<u8>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CheckpointError {
    #[error("signature verification failed")]
    BadSignature,
    #[error("empty signature")]
    EmptySignature,
}

fn mac_for(last_id: u64, chain_head: &str, secret: &[u8]) -> HmacSha256 {
    // HMAC accepts keys of any length, so this cannot fail.
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(format!("{last_id}:{chain_head}").as_bytes());
    mac
}

pub fn sign_checkpoint(last_id: u64, chain_head: &str, secret: &[u8]) -> Checkpoint {
    let signature = mac_for(last_id, chain_head, secret)
        .finalize()
        .into_bytes()
        .to_vec();
    Checkpoint {
        last_id,
        chain_head: chain_head.to_string(),
        signature,
    }
}

/// Constant-time comparison, done by the MAC implementation.
pub fn verify_checkpoint_signature(
    checkpoint: &Checkpoint,
    secret: &[u8],
) -> Result<(), CheckpointError> {
    if checkpoint.signature.is_empty() {
        return Err(CheckpointError::EmptySignature);
    }
    mac_for(checkpoint.last_id, &checkpoint.chain_head, secret)
        .verify_slice(&checkpoint.signature)
        .map_err(|_| CheckpointError::BadSignature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let secret = b"test-checkpoint-secret-do-not-use";
        let cp = sign_checkpoint(42, "abc123", secret);
        assert!(verify_checkpoint_signature(&cp, secret).is_ok());
        let mut bad = cp.clone();
        bad.signature[0] ^= 0xff;
        assert_eq!(
            verify_checkpoint_signature(&bad, secret),
            Err(CheckpointError::BadSignature)
        );
    }

    #[test]
    fn a_different_head_or_key_does_not_verify() {
        let cp = sign_checkpoint(42, "abc123", b"key-one");
        let mut moved = cp.clone();
        moved.chain_head = "abc124".into();
        assert!(verify_checkpoint_signature(&moved, b"key-one").is_err());
        assert!(verify_checkpoint_signature(&cp, b"key-two").is_err());
    }

    #[test]
    fn extending_a_signed_payload_is_not_possible_without_the_key() {
        // A signature for head "abc" is not valid for head "abc:extension".
        let cp = sign_checkpoint(7, "abc", b"key");
        let mut extended = cp.clone();
        extended.chain_head = "abc:extension".into();
        assert!(verify_checkpoint_signature(&extended, b"key").is_err());
    }
}
