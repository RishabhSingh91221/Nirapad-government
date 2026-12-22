//! Single-step worker: claim → heartbeat → handle → complete / retry / dead-letter.
//! Handlers notify only; no dispatch.

use super::store::{OutboxStore, MAX_ATTEMPTS};
use nirapad_domain::retry::{apply_jitter, backoff_secs, RetrySchedule};
use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum WorkerError {
    #[error("handler failed: {0}")]
    Handler(String),
    #[error("store error")]
    Store,
}

/// Handle one event. Returns Ok if completed, Err if should retry.
pub type Handler = fn(topic: &str, payload: &str) -> Result<(), String>;

/// Phase 0 handlers: notify only, never dispatch.
pub fn default_handler(topic: &str, payload: &str) -> Result<(), String> {
    match topic {
        "dataset.version.published" | "hazard.transitioned" => Ok(()),
        // Recorded only. Phase 0 has no transport that sends.
        "notification.shadow" => Ok(()),
        // A tick must name a known job. Each job's runner is added with that job; a job
        // without a runner yet completes its tick with no effect, and docs/BUILD-LOG.md says so.
        "job.tick" => crate::jobs::validate_tick(payload).map(|_| ()),
        other => Err(format!("unknown topic: {other}")),
    }
}

/// Anything that processes one claimed event. Job runners implement this because they need
/// database and object-storage access; plain functions go through `FnHandler`.
#[async_trait::async_trait]
pub trait EventHandler: Send + Sync {
    async fn handle(&self, topic: &str, payload: &str) -> Result<(), String>;
}

struct FnHandler(Handler);

#[async_trait::async_trait]
impl EventHandler for FnHandler {
    async fn handle(&self, topic: &str, payload: &str) -> Result<(), String> {
        (self.0)(topic, payload)
    }
}

/// Claim at most one event with a plain function handler. Returns Ok(true) if one was claimed.
pub async fn handle_once(
    store: &dyn OutboxStore,
    owner: &str,
    now: i64,
    lease_secs: i64,
    handler: Handler,
    unit_random: f64,
) -> Result<bool, WorkerError> {
    handle_once_with(
        store,
        owner,
        now,
        lease_secs,
        &FnHandler(handler),
        unit_random,
    )
    .await
}

/// Claim at most one event and process it with the given handler. Returns Ok(true) if an
/// event was claimed.
pub async fn handle_once_with(
    store: &dyn OutboxStore,
    owner: &str,
    now: i64,
    lease_secs: i64,
    handler: &dyn EventHandler,
    unit_random: f64,
) -> Result<bool, WorkerError> {
    let Some(ev) = store
        .claim(owner, now, lease_secs)
        .await
        .map_err(|_| WorkerError::Store)?
    else {
        return Ok(false);
    };

    // The handler runs under the lease; the heartbeat extends it before the work starts.
    store
        .heartbeat(ev.id, owner, now, lease_secs)
        .await
        .map_err(|_| WorkerError::Store)?;

    match handler.handle(&ev.topic, &ev.payload).await {
        Ok(()) => {
            store
                .complete(ev.id, owner)
                .await
                .map_err(|_| WorkerError::Store)?;
            Ok(true)
        }
        Err(err) => {
            if ev.attempts >= MAX_ATTEMPTS {
                store
                    .dead_letter(ev.id, owner, &err)
                    .await
                    .map_err(|_| WorkerError::Store)?;
            } else {
                let schedule = RetrySchedule::default();
                let base = backoff_secs(&schedule, ev.attempts.saturating_sub(1));
                let delay = apply_jitter(base, 0.25, unit_random);
                store
                    .retry(ev.id, owner, now + delay as i64, &err)
                    .await
                    .map_err(|_| WorkerError::Store)?;
            }
            Err(WorkerError::Handler(err))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outbox::store::MemoryOutbox;

    #[tokio::test]
    async fn success_path() {
        let store = MemoryOutbox::new();
        store
            .enqueue("dataset.version.published", "{}", 0)
            .await
            .unwrap();
        let handled = handle_once(&store, "w1", 0, 30, default_handler, 0.5)
            .await
            .unwrap();
        assert!(handled);
    }

    #[tokio::test]
    async fn unknown_topic_retries() {
        let store = MemoryOutbox::new();
        store.enqueue("nope", "{}", 0).await.unwrap();
        let err = handle_once(&store, "w1", 0, 30, default_handler, 0.5)
            .await
            .unwrap_err();
        assert!(matches!(err, WorkerError::Handler(_)));
    }
}
