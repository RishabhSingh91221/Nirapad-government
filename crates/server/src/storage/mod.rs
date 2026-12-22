//! Object storage behind one trait: a local filesystem adapter (development and tests) and an
//! R2 adapter (S3-compatible, SigV4). The R2 adapter is compiled and unit-tested with a fake
//! transport; it has not been run against Cloudflare.

pub mod r2;

use async_trait::async_trait;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::path::{Component as PathComponent, Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum StorageError {
    #[error("invalid object key")]
    InvalidKey,
    #[error("object not found")]
    NotFound,
    #[error("transport failed")]
    Transport,
    #[error("link expired or signature invalid")]
    BadLink,
}

#[async_trait]
pub trait ObjectStore: Send + Sync {
    async fn put(&self, key: &str, bytes: &[u8], content_type: &str) -> Result<(), StorageError>;
    async fn get(&self, key: &str) -> Result<Vec<u8>, StorageError>;
    async fn delete(&self, key: &str) -> Result<(), StorageError>;
    /// A link that stops working after `ttl_secs` from `now` (unix seconds).
    fn presign_get(&self, key: &str, ttl_secs: u64, now: i64) -> Result<String, StorageError>;
}

/// Keys: 1 to 512 characters from [A-Za-z0-9._/-], no empty or dot segments, no leading slash.
pub fn validate_key(key: &str) -> Result<(), StorageError> {
    if key.is_empty() || key.len() > 512 || key.starts_with('/') {
        return Err(StorageError::InvalidKey);
    }
    if !key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
    {
        return Err(StorageError::InvalidKey);
    }
    if key
        .split('/')
        .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return Err(StorageError::InvalidKey);
    }
    Ok(())
}

type HmacSha256 = Hmac<Sha256>;

fn hmac_hex(secret: &[u8], msg: &str) -> String {
    let mut m = HmacSha256::new_from_slice(secret).expect("hmac accepts any key length");
    m.update(msg.as_bytes());
    hex::encode(m.finalize().into_bytes())
}

/// Local filesystem store. Links are HMAC-signed with a server secret and carry an expiry.
pub struct LocalStore {
    root: PathBuf,
    secret: Vec<u8>,
}

impl LocalStore {
    pub fn new(root: impl Into<PathBuf>, secret: &[u8]) -> Self {
        Self {
            root: root.into(),
            secret: secret.to_vec(),
        }
    }

    fn path(&self, key: &str) -> Result<PathBuf, StorageError> {
        validate_key(key)?;
        let rel = Path::new(key);
        if rel
            .components()
            .any(|c| !matches!(c, PathComponent::Normal(_)))
        {
            return Err(StorageError::InvalidKey);
        }
        Ok(self.root.join(rel))
    }

    /// Verifies a link produced by `presign_get` for `key` at time `now`.
    pub fn verify_link(
        &self,
        key: &str,
        expires: i64,
        sig: &str,
        now: i64,
    ) -> Result<(), StorageError> {
        if now > expires {
            return Err(StorageError::BadLink);
        }
        let expected = hmac_hex(&self.secret, &format!("GET\n{key}\n{expires}"));
        if constant_time_eq(expected.as_bytes(), sig.as_bytes()) {
            Ok(())
        } else {
            Err(StorageError::BadLink)
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[async_trait]
impl ObjectStore for LocalStore {
    async fn put(&self, key: &str, bytes: &[u8], _content_type: &str) -> Result<(), StorageError> {
        let p = self.path(key)?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|_| StorageError::Transport)?;
        }
        std::fs::write(&p, bytes).map_err(|_| StorageError::Transport)
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        let p = self.path(key)?;
        std::fs::read(&p).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => StorageError::NotFound,
            _ => StorageError::Transport,
        })
    }

    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        let p = self.path(key)?;
        std::fs::remove_file(&p).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => StorageError::NotFound,
            _ => StorageError::Transport,
        })
    }

    fn presign_get(&self, key: &str, ttl_secs: u64, now: i64) -> Result<String, StorageError> {
        validate_key(key)?;
        let expires = now + ttl_secs as i64;
        let sig = hmac_hex(&self.secret, &format!("GET\n{key}\n{expires}"));
        Ok(format!("local://{key}?expires={expires}&sig={sig}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_rules() {
        assert!(validate_key("media/2026/a.jpg").is_ok());
        assert_eq!(validate_key("../etc/passwd"), Err(StorageError::InvalidKey));
        assert_eq!(validate_key("/abs"), Err(StorageError::InvalidKey));
        assert_eq!(validate_key("a//b"), Err(StorageError::InvalidKey));
        assert_eq!(validate_key("a b"), Err(StorageError::InvalidKey));
    }

    #[tokio::test]
    async fn local_round_trip_delete_and_missing() {
        let dir = std::env::temp_dir().join(format!("nirapad-local-{}", std::process::id()));
        let s = LocalStore::new(&dir, b"secret");
        s.put("x/y.bin", b"hello", "application/octet-stream")
            .await
            .unwrap();
        assert_eq!(s.get("x/y.bin").await.unwrap(), b"hello");
        s.delete("x/y.bin").await.unwrap();
        assert_eq!(s.get("x/y.bin").await.unwrap_err(), StorageError::NotFound);
        assert_eq!(
            s.put("../escape", b"no", "x").await.unwrap_err(),
            StorageError::InvalidKey
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_link_expires_and_rejects_tampering() {
        let s = LocalStore::new(std::env::temp_dir(), b"secret");
        let link = s.presign_get("m/a.jpg", 300, 1000).unwrap();
        let q: std::collections::HashMap<&str, &str> = link
            .split_once('?')
            .unwrap()
            .1
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .collect();
        let exp: i64 = q["expires"].parse().unwrap();
        assert!(s.verify_link("m/a.jpg", exp, q["sig"], 1100).is_ok());
        assert_eq!(
            s.verify_link("m/a.jpg", exp, q["sig"], 1301),
            Err(StorageError::BadLink)
        );
        assert_eq!(
            s.verify_link("m/b.jpg", exp, q["sig"], 1100),
            Err(StorageError::BadLink)
        );
    }
}

/// Builds the production object store from the S3_* settings (Cloudflare R2 or any S3-compatible
/// endpoint). Returns `None` when any setting is missing, so the caller can refuse to start.
pub fn r2_from_env() -> Option<std::sync::Arc<dyn ObjectStore>> {
    let get = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let cfg = r2::R2Config {
        endpoint: get("S3_ENDPOINT")?,
        bucket: get("S3_BUCKET")?,
        access_key: get("S3_ACCESS_KEY_ID")?,
        secret_key: get("S3_SECRET_ACCESS_KEY")?,
        region: get("S3_REGION").unwrap_or_else(|| "auto".into()),
    };
    let transport = std::sync::Arc::new(r2::ReqwestTransport::new().ok()?);
    Some(std::sync::Arc::new(r2::R2Store::new(cfg, transport)))
}
