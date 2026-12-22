//! Session tokens: 32-byte random, SHA-256 at rest, 8-hour default expiry.

use rand::RngCore;
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const DEFAULT_TTL_SECS: i64 = 8 * 3600;
pub const TOKEN_BYTES: usize = 32;

#[derive(Debug, Error, PartialEq)]
pub enum SessionError {
    #[error("invalid token encoding")]
    InvalidEncoding,
    #[error("token expired")]
    Expired,
    #[error("token revoked")]
    Revoked,
}

/// Generate a new opaque session token (base64url, no padding) and its at-rest hash.
pub fn issue_token() -> (String, String) {
    let mut raw = [0u8; TOKEN_BYTES];
    rand::thread_rng().fill_bytes(&mut raw);
    let token = base64_url_encode(&raw);
    let hash = hash_token(&token);
    (token, hash)
}

pub fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    hex::encode(digest)
}

pub fn is_expired(created_at: i64, ttl_secs: i64, now: i64) -> bool {
    now > created_at + ttl_secs
}

fn base64_url_encode(data: &[u8]) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    URL_SAFE_NO_PAD.encode(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_decode() {
        let (token, hash) = issue_token();
        assert_eq!(hash_token(&token), hash);
        assert_ne!(token, hash);
        assert!(token.len() > 20);
    }

    #[test]
    fn expiry() {
        assert!(!is_expired(1000, 100, 1099));
        assert!(is_expired(1000, 100, 1101));
    }
}
