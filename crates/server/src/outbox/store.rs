use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Mutex;
use thiserror::Error;

pub const MAX_ATTEMPTS: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxStatus {
    Pending,
    Leased,
    Completed,
    DeadLetter,
}

#[derive(Debug, Clone)]
pub struct OutboxEvent {
    pub id: i64,
    pub topic: String,
    pub payload: String,
    pub attempts: u32,
    pub available_at: i64,
    pub lease_owner: Option<String>,
    pub lease_expires: Option<i64>,
    pub status: OutboxStatus,
    pub last_error: Option<String>,
}

#[derive(Debug, Error, PartialEq)]
pub enum OutboxError {
    #[error("not found")]
    NotFound,
    #[error("lease not held")]
    LeaseNotHeld,
    #[error("already completed")]
    AlreadyCompleted,
    #[error("payload must be JSON")]
    InvalidPayload,
    #[error("store unavailable")]
    Unavailable,
}

/// Durable event queue with leased claims. A claimed event is invisible to other claimers
/// until its lease expires or the owner completes, retries or dead-letters it.
#[async_trait]
pub trait OutboxStore: Send + Sync {
    async fn enqueue(
        &self,
        topic: &str,
        payload: &str,
        now: i64,
    ) -> Result<OutboxEvent, OutboxError>;
    async fn claim(
        &self,
        owner: &str,
        now: i64,
        lease_secs: i64,
    ) -> Result<Option<OutboxEvent>, OutboxError>;
    async fn heartbeat(
        &self,
        id: i64,
        owner: &str,
        now: i64,
        lease_secs: i64,
    ) -> Result<(), OutboxError>;
    async fn complete(&self, id: i64, owner: &str) -> Result<(), OutboxError>;
    async fn retry(
        &self,
        id: i64,
        owner: &str,
        available_at: i64,
        error: &str,
    ) -> Result<(), OutboxError>;
    async fn dead_letter(&self, id: i64, owner: &str, error: &str) -> Result<(), OutboxError>;
    async fn get(&self, id: i64) -> Result<OutboxEvent, OutboxError>;
}

#[derive(Default)]
pub struct MemoryOutbox {
    inner: Mutex<Mem>,
}

#[derive(Default)]
struct Mem {
    next_id: i64,
    events: HashMap<i64, OutboxEvent>,
}

impl MemoryOutbox {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl OutboxStore for MemoryOutbox {
    async fn enqueue(
        &self,
        topic: &str,
        payload: &str,
        now: i64,
    ) -> Result<OutboxEvent, OutboxError> {
        serde_json::from_str::<serde_json::Value>(payload)
            .map_err(|_| OutboxError::InvalidPayload)?;
        let mut m = self.inner.lock().expect("outbox lock");
        m.next_id += 1;
        let ev = OutboxEvent {
            id: m.next_id,
            topic: topic.into(),
            payload: payload.into(),
            attempts: 0,
            available_at: now,
            lease_owner: None,
            lease_expires: None,
            status: OutboxStatus::Pending,
            last_error: None,
        };
        m.events.insert(ev.id, ev.clone());
        Ok(ev)
    }

    async fn claim(
        &self,
        owner: &str,
        now: i64,
        lease_secs: i64,
    ) -> Result<Option<OutboxEvent>, OutboxError> {
        let mut m = self.inner.lock().expect("outbox lock");
        // Oldest eligible event first, then lowest id, so the order is deterministic.
        let mut candidates: Vec<(i64, i64)> = m
            .events
            .values()
            .filter(|ev| {
                ev.status != OutboxStatus::Completed && ev.status != OutboxStatus::DeadLetter
            })
            .filter(|ev| ev.available_at <= now)
            .filter(|ev| match (&ev.lease_owner, ev.lease_expires) {
                (None, _) => true,
                (_, Some(exp)) => exp <= now,
                _ => false,
            })
            .map(|ev| (ev.available_at, ev.id))
            .collect();
        candidates.sort_unstable();
        let Some(&(_, id)) = candidates.first() else {
            return Ok(None);
        };
        let ev = m.events.get_mut(&id).expect("candidate exists");
        ev.lease_owner = Some(owner.into());
        ev.lease_expires = Some(now + lease_secs);
        ev.attempts += 1;
        ev.status = OutboxStatus::Leased;
        Ok(Some(ev.clone()))
    }

    async fn heartbeat(
        &self,
        id: i64,
        owner: &str,
        now: i64,
        lease_secs: i64,
    ) -> Result<(), OutboxError> {
        let mut m = self.inner.lock().expect("outbox lock");
        let ev = m.events.get_mut(&id).ok_or(OutboxError::NotFound)?;
        if ev.lease_owner.as_deref() != Some(owner) || ev.lease_expires.map_or(true, |e| e <= now) {
            return Err(OutboxError::LeaseNotHeld);
        }
        ev.lease_expires = Some(now + lease_secs);
        Ok(())
    }

    async fn complete(&self, id: i64, owner: &str) -> Result<(), OutboxError> {
        let mut m = self.inner.lock().expect("outbox lock");
        let ev = m.events.get_mut(&id).ok_or(OutboxError::NotFound)?;
        if ev.status == OutboxStatus::Completed {
            return Err(OutboxError::AlreadyCompleted);
        }
        if ev.lease_owner.as_deref() != Some(owner) {
            return Err(OutboxError::LeaseNotHeld);
        }
        ev.status = OutboxStatus::Completed;
        ev.lease_owner = None;
        ev.lease_expires = None;
        Ok(())
    }

    async fn retry(
        &self,
        id: i64,
        owner: &str,
        available_at: i64,
        error: &str,
    ) -> Result<(), OutboxError> {
        let mut m = self.inner.lock().expect("outbox lock");
        let ev = m.events.get_mut(&id).ok_or(OutboxError::NotFound)?;
        if ev.lease_owner.as_deref() != Some(owner) {
            return Err(OutboxError::LeaseNotHeld);
        }
        ev.status = OutboxStatus::Pending;
        ev.available_at = available_at;
        ev.lease_owner = None;
        ev.lease_expires = None;
        ev.last_error = Some(error.into());
        Ok(())
    }

    async fn dead_letter(&self, id: i64, owner: &str, error: &str) -> Result<(), OutboxError> {
        let mut m = self.inner.lock().expect("outbox lock");
        let ev = m.events.get_mut(&id).ok_or(OutboxError::NotFound)?;
        if ev.lease_owner.as_deref() != Some(owner) {
            return Err(OutboxError::LeaseNotHeld);
        }
        ev.status = OutboxStatus::DeadLetter;
        ev.lease_owner = None;
        ev.lease_expires = None;
        ev.last_error = Some(error.into());
        Ok(())
    }

    async fn get(&self, id: i64) -> Result<OutboxEvent, OutboxError> {
        self.inner
            .lock()
            .expect("outbox lock")
            .events
            .get(&id)
            .cloned()
            .ok_or(OutboxError::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn claim_complete() {
        let store = MemoryOutbox::new();
        let ev = store.enqueue("test.topic", "{}", 1000).await.unwrap();
        let claimed = store.claim("worker-1", 1000, 30).await.unwrap().unwrap();
        assert_eq!(claimed.id, ev.id);
        assert_eq!(claimed.attempts, 1);
        store.complete(claimed.id, "worker-1").await.unwrap();
        assert!(store.claim("worker-1", 1000, 30).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn lease_required_for_complete() {
        let store = MemoryOutbox::new();
        let ev = store.enqueue("t", "{}", 0).await.unwrap();
        store.claim("a", 0, 30).await.unwrap();
        assert_eq!(
            store.complete(ev.id, "b").await.unwrap_err(),
            OutboxError::LeaseNotHeld
        );
    }

    #[tokio::test]
    async fn leased_event_is_not_claimed_twice() {
        let store = MemoryOutbox::new();
        store.enqueue("t", "{}", 0).await.unwrap();
        assert!(store.claim("a", 0, 30).await.unwrap().is_some());
        assert!(store.claim("b", 10, 30).await.unwrap().is_none());
        // After the lease expires another worker may take it.
        assert!(store.claim("b", 31, 30).await.unwrap().is_some());
    }
}
