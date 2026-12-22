//! Scheduled jobs. The scheduler turns the clock into one slot per job per cadence period.
//! Each slot is recorded once in `scheduled_jobs` and its outbox event is written in the same
//! transaction, so a crash can neither lose a slot nor enqueue it twice. Jobs record results
//! and never dispatch an alert.

pub mod pg;
pub mod runners;

use async_trait::async_trait;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobSpec {
    pub name: &'static str,
    pub cadence_secs: i64,
}

/// Every recurring job, with its cadence. Each has a runner in `runners::run`, and a test checks
/// that every name here is known there.
pub const JOBS: &[JobSpec] = &[
    JobSpec {
        name: "evaluation",
        cadence_secs: 60,
    },
    JobSpec {
        name: "verifier",
        cadence_secs: 3_600,
    },
    JobSpec {
        name: "token_cleanup",
        cadence_secs: 3_600,
    },
    JobSpec {
        name: "backup_check",
        cadence_secs: 86_400,
    },
    JobSpec {
        name: "retention",
        cadence_secs: 86_400,
    },
    JobSpec {
        name: "drift_check",
        cadence_secs: 86_400,
    },
    JobSpec {
        name: "access_review_overdue",
        cadence_secs: 3_600,
    },
];

/// Outbox topic carrying one scheduled slot.
pub const TOPIC: &str = "job.tick";

pub fn spec(name: &str) -> Option<&'static JobSpec> {
    JOBS.iter().find(|j| j.name == name)
}

/// Start of the cadence period containing `now` (unix seconds). Pure: the same instant always
/// yields the same slot, so repeated ticks inside one period schedule nothing new.
pub fn slot_start(now: i64, cadence_secs: i64) -> i64 {
    now.div_euclid(cadence_secs) * cadence_secs
}

pub fn payload(name: &str, slot: i64) -> String {
    serde_json::json!({ "job": name, "slot": slot }).to_string()
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum JobError {
    #[error("store unavailable")]
    Unavailable,
}

#[async_trait]
pub trait JobStore: Send + Sync {
    /// Records the slot and enqueues its outbox event atomically.
    /// Returns `false` when this slot was already recorded.
    async fn schedule(&self, name: &str, slot: i64, payload: &str) -> Result<bool, JobError>;
}

/// Schedules every job whose slot for `now` is not yet recorded. Returns the names newly
/// scheduled in this call.
pub async fn tick(store: &dyn JobStore, now: i64) -> Result<Vec<String>, JobError> {
    let mut created = Vec::new();
    for job in JOBS {
        let slot = slot_start(now, job.cadence_secs);
        if store
            .schedule(job.name, slot, &payload(job.name, slot))
            .await?
        {
            created.push(job.name.to_string());
        }
    }
    Ok(created)
}

/// Worker-side check of a `job.tick` payload. Returns the job it names, or why it is refused.
/// Refused payloads are retried and then dead-lettered, never silently completed.
pub fn validate_tick(payload: &str) -> Result<&'static JobSpec, String> {
    let v: serde_json::Value =
        serde_json::from_str(payload).map_err(|_| "payload is not JSON".to_string())?;
    let name = v
        .get("job")
        .and_then(|j| j.as_str())
        .ok_or_else(|| "missing job name".to_string())?;
    spec(name).ok_or_else(|| format!("unknown job: {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemoryJobStore {
        slots: Mutex<HashSet<(String, i64)>>,
        events: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl JobStore for MemoryJobStore {
        async fn schedule(&self, name: &str, slot: i64, payload: &str) -> Result<bool, JobError> {
            let fresh = self
                .slots
                .lock()
                .map_err(|_| JobError::Unavailable)?
                .insert((name.to_string(), slot));
            if fresh {
                self.events
                    .lock()
                    .map_err(|_| JobError::Unavailable)?
                    .push(payload.to_string());
            }
            Ok(fresh)
        }
    }

    #[test]
    fn slot_is_start_of_cadence_period() {
        assert_eq!(slot_start(125, 60), 120);
        assert_eq!(slot_start(120, 60), 120);
        assert_eq!(slot_start(179, 60), 120);
        assert_eq!(slot_start(180, 60), 180);
    }

    #[test]
    fn slot_is_stable_for_negative_clock_values() {
        assert_eq!(slot_start(-1, 60), -60);
    }

    #[test]
    fn payload_round_trips_through_validation() {
        let p = payload("retention", 86_400);
        let spec = validate_tick(&p).expect("known job");
        assert_eq!(spec.name, "retention");
    }

    #[test]
    fn unknown_or_malformed_ticks_are_refused() {
        assert!(validate_tick("not json").is_err());
        assert!(validate_tick("{}").is_err());
        assert!(validate_tick(r#"{"job":"send_sms"}"#).is_err());
    }

    #[test]
    fn no_job_name_suggests_dispatch() {
        for job in JOBS {
            let n = job.name.to_ascii_lowercase();
            for banned in ["dispatch", "send", "sms", "push", "webhook"] {
                assert!(!n.contains(banned), "job name {n} suggests dispatch");
            }
        }
    }

    #[tokio::test]
    async fn tick_schedules_each_job_once_per_slot() {
        let store = MemoryJobStore::default();
        let first = tick(&store, 1_000_000).await.expect("tick");
        assert_eq!(first.len(), JOBS.len());
        // A second tick inside the same cadence periods schedules nothing.
        let again = tick(&store, 1_000_001).await.expect("tick");
        assert!(again.is_empty());
        assert_eq!(store.events.lock().expect("events").len(), JOBS.len());
    }

    #[tokio::test]
    async fn next_period_schedules_again() {
        let store = MemoryJobStore::default();
        tick(&store, 1_000_000).await.expect("tick");
        // One day later every daily job and every hourly job has a new slot.
        let later = tick(&store, 1_000_000 + 86_400).await.expect("tick");
        assert!(later.iter().any(|n| n == "evaluation"));
        assert!(later.iter().any(|n| n == "verifier"));
        assert!(later.iter().any(|n| n == "retention"));
    }
}
