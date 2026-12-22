use async_trait::async_trait;
use nirapad_audit_core::{row_hash, verify_chain, AuditEvent, AuditRecord, GENESIS_HASH};
use std::sync::Mutex;
use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum AuditStoreError {
    #[error("chain error: {0}")]
    Chain(String),
    #[error("store unavailable")]
    Unavailable,
}

/// Append-only, hash-chained audit log. Implemented in memory (tests) and PostgreSQL (runtime).
#[async_trait]
pub trait AuditStore: Send + Sync {
    async fn append(
        &self,
        actor: &str,
        action: &str,
        detail: &str,
        correlation_id: &str,
        occurred_at_unix: i64,
    ) -> Result<AuditRecord, AuditStoreError>;
    async fn verify(&self) -> Result<(), AuditStoreError>;
    async fn len(&self) -> Result<usize, AuditStoreError>;
    async fn is_empty(&self) -> Result<bool, AuditStoreError> {
        Ok(self.len().await? == 0)
    }
}

#[derive(Default)]
pub struct MemoryAuditStore {
    inner: Mutex<Vec<AuditRecord>>,
}

impl MemoryAuditStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl AuditStore for MemoryAuditStore {
    async fn append(
        &self,
        actor: &str,
        action: &str,
        detail: &str,
        correlation_id: &str,
        occurred_at_unix: i64,
    ) -> Result<AuditRecord, AuditStoreError> {
        let mut records = self.inner.lock().expect("audit lock");
        let seq = (records.len() as u64) + 1;
        let prev_hash = match records.last() {
            Some(r) => r.hash.clone(),
            None => GENESIS_HASH.to_string(),
        };
        let event = AuditEvent {
            seq,
            prev_hash,
            actor: actor.into(),
            action: action.into(),
            detail: detail.into(),
            correlation_id: correlation_id.into(),
            occurred_at_unix,
        };
        let hash = row_hash(&event);
        let record = AuditRecord { event, hash };
        records.push(record.clone());
        Ok(record)
    }

    async fn verify(&self) -> Result<(), AuditStoreError> {
        let records = self.inner.lock().expect("audit lock");
        verify_chain(&records).map_err(|e| AuditStoreError::Chain(e.to_string()))
    }

    async fn len(&self) -> Result<usize, AuditStoreError> {
        Ok(self.inner.lock().expect("audit lock").len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn append_and_verify() {
        let store = MemoryAuditStore::new();
        store
            .append("user:1", "login", "{}", "corr-1", 1000)
            .await
            .unwrap();
        store
            .append("user:1", "logout", "{}", "corr-2", 1001)
            .await
            .unwrap();
        assert_eq!(store.len().await.unwrap(), 2);
        assert!(store.verify().await.is_ok());
    }

    #[tokio::test]
    async fn tamper_detected() {
        let store = MemoryAuditStore::new();
        store
            .append("user:1", "action", "{}", "c", 1)
            .await
            .unwrap();
        {
            let mut records = store.inner.lock().unwrap();
            records[0].event.detail = "TAMPERED".into();
        }
        assert!(store.verify().await.is_err());
    }
}
