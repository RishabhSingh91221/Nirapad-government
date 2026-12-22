//! Outbox on PostgreSQL: leased claims, heartbeats, retries, dead letters, and two
//! concurrent claimers that never receive the same lease.
//! Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).

mod common_pg;

use std::collections::HashSet;
use std::sync::Arc;

use nirapad_server::outbox::store::{OutboxError, OutboxStatus, OutboxStore, MAX_ATTEMPTS};
use nirapad_server::outbox::worker::{default_handler, handle_once};
use nirapad_server::outbox::PgOutbox;

use common_pg::*;

/// The outbox is one shared queue. Tests here claim from it, so they run one at a time;
/// otherwise one test's loop can lease and complete another test's events.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Far enough in the future that every event enqueued by these tests is available,
/// but the value is still a plain unix timestamp for the app clock.
fn now_base() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + 10_000_000 // keeps this test's events ahead of any earlier run's leases
}

#[tokio::test]
async fn enqueue_claim_complete_round_trip() {
    let _g = SERIAL.lock().await;
    let (_o, app) = pools(8).await;
    let store = PgOutbox::new(app);
    let now = now_base();
    let ev = store
        .enqueue("dataset.version.published", r#"{"v":1}"#, now)
        .await
        .unwrap();
    assert_eq!(ev.status, OutboxStatus::Pending);
    let claimed = store.claim("w-a", now, 30).await.unwrap();
    // Another earlier event may be claimable first; claim until ours appears.
    let mut mine = claimed.filter(|c| c.id == ev.id);
    if mine.is_none() {
        // Our event may sit behind older pending events from earlier runs; drain them.
        loop {
            match store.claim("w-a", now, 30).await.unwrap() {
                Some(c) if c.id == ev.id => {
                    mine = Some(c);
                    break;
                }
                Some(c) => store.complete(c.id, "w-a").await.unwrap(),
                None => break,
            }
        }
    }
    let mine = mine.expect("our event is claimed");
    assert_eq!(mine.attempts, 1);
    assert_eq!(mine.payload.replace(' ', ""), r#"{"v":1}"#);
    store.complete(mine.id, "w-a").await.unwrap();
    assert_eq!(
        store.get(mine.id).await.unwrap().status,
        OutboxStatus::Completed
    );
    assert_eq!(
        store.complete(mine.id, "w-a").await.unwrap_err(),
        OutboxError::AlreadyCompleted
    );
    assert_eq!(
        store.get(i64::MAX - 1).await.unwrap_err(),
        OutboxError::NotFound
    );
}

#[tokio::test]
async fn invalid_payload_is_refused() {
    let _g = SERIAL.lock().await;
    let (_o, app) = pools(4).await;
    let store = PgOutbox::new(app);
    assert_eq!(
        store
            .enqueue("t", "not json", now_base())
            .await
            .unwrap_err(),
        OutboxError::InvalidPayload
    );
}

#[tokio::test]
async fn leased_event_is_not_claimable_until_lease_expires() {
    let _g = SERIAL.lock().await;
    let (_o, app) = pools(8).await;
    let store = PgOutbox::new(app);
    let t = now_base();
    let ev = store.enqueue("lease.test", "{}", t).await.unwrap();

    // Worker A takes the lease at t with 30 seconds.
    let a = loop {
        let c = store
            .claim("worker-a", t, 30)
            .await
            .unwrap()
            .expect("something to claim");
        if c.id == ev.id {
            break c;
        }
        store.complete(c.id, "worker-a").await.unwrap();
    };
    // Worker B, still within the lease, must not receive it.
    let mut b_ids = HashSet::new();
    while let Some(c) = store.claim("worker-b", t + 5, 30).await.unwrap() {
        b_ids.insert(c.id);
        store.complete(c.id, "worker-b").await.unwrap();
    }
    assert!(
        !b_ids.contains(&a.id),
        "a leased event must not be claimed by another worker"
    );

    // Heartbeat by the owner extends the lease; a non-owner cannot.
    store.heartbeat(a.id, "worker-a", t + 10, 30).await.unwrap();
    assert_eq!(
        store
            .heartbeat(a.id, "worker-b", t + 10, 30)
            .await
            .unwrap_err(),
        OutboxError::LeaseNotHeld
    );

    // After the owner stops heartbeating and the lease expires, a second worker can claim it.
    let re = loop {
        let c = store
            .claim("worker-b", t + 60, 30)
            .await
            .unwrap()
            .expect("reclaimable");
        if c.id == ev.id {
            break c;
        }
        store.complete(c.id, "worker-b").await.unwrap();
    };
    assert_eq!(re.attempts, 2);
    assert_eq!(re.lease_owner.as_deref(), Some("worker-b"));
    // The first owner has lost the lease: its heartbeat and completion are refused.
    assert_eq!(
        store
            .heartbeat(a.id, "worker-a", t + 61, 30)
            .await
            .unwrap_err(),
        OutboxError::LeaseNotHeld
    );
    assert_eq!(
        store.complete(a.id, "worker-a").await.unwrap_err(),
        OutboxError::LeaseNotHeld
    );
    store.complete(re.id, "worker-b").await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_concurrent_claimers_never_share_an_event() {
    let _g = SERIAL.lock().await;
    let (_o, app) = pools(16).await;
    let store = Arc::new(PgOutbox::new(app));
    let t = now_base() + 100_000;
    let mut enqueued = HashSet::new();
    for i in 0..60 {
        let ev = store
            .enqueue("concurrency.test", &format!(r#"{{"i":{i}}}"#), t)
            .await
            .unwrap();
        enqueued.insert(ev.id);
    }
    let mut tasks = Vec::new();
    for owner in ["claimer-1", "claimer-2"] {
        let s = store.clone();
        tasks.push(tokio::spawn(async move {
            let mut got = Vec::new();
            // Claim without completing, so each claim is a live lease held by this claimer.
            // SKIP LOCKED can return None while the other claimer holds rows, so the
            // guarantee tested here is "no event is leased twice", not "one claimer drains all".
            while let Some(c) = s.claim(owner, t, 600).await.unwrap() {
                got.push(c.id);
            }
            got
        }));
    }
    let mut all = Vec::new();
    for task in tasks {
        all.extend(task.await.unwrap());
    }
    // A final sequential drain picks up rows that a concurrent claimer skipped.
    while let Some(c) = store.claim("claimer-drain", t, 600).await.unwrap() {
        all.push(c.id);
    }
    let unique: HashSet<i64> = all.iter().copied().collect();
    assert_eq!(
        unique.len(),
        all.len(),
        "no event may be leased to two claimers"
    );
    let missing: Vec<i64> = enqueued
        .iter()
        .copied()
        .filter(|id| !unique.contains(id))
        .collect();
    if !missing.is_empty() {
        for id in &missing {
            let ev = store.get(*id).await.unwrap();
            eprintln!(
                "missing id={id} status={:?} owner={:?} exp={:?} attempts={} avail={}",
                ev.status, ev.lease_owner, ev.lease_expires, ev.attempts, ev.available_at
            );
        }
        eprintln!("t={t} claimed={} enqueued={}", unique.len(), enqueued.len());
    }
    assert!(
        missing.is_empty(),
        "every enqueued event is claimed exactly once: {} missing",
        missing.len()
    );
    // Leases are left to expire: they are at least 600 seconds ahead of every other test.
}

#[tokio::test]
async fn retry_waits_for_backoff_and_dead_letter_is_final() {
    let _g = SERIAL.lock().await;
    let (_o, app) = pools(8).await;
    let store = PgOutbox::new(app);
    let t = now_base() + 200_000;
    let ev = store.enqueue("retry.test", "{}", t).await.unwrap();
    let c = loop {
        let c = store.claim("w", t, 30).await.unwrap().expect("claim");
        if c.id == ev.id {
            break c;
        }
        store.complete(c.id, "w").await.unwrap();
    };
    store.retry(c.id, "w", t + 120, "boom").await.unwrap();
    let after = store.get(c.id).await.unwrap();
    assert_eq!(after.status, OutboxStatus::Pending);
    assert_eq!(after.last_error.as_deref(), Some("boom"));
    // Not claimable before its retry time.
    let early = store.claim("w", t + 60, 30).await.unwrap();
    assert!(early.map_or(true, |e| e.id != c.id));

    // Claim at t+120 and dead-letter it: never claimable again.
    let c2 = loop {
        let c = store
            .claim("w", t + 120, 30)
            .await
            .unwrap()
            .expect("claim after backoff");
        if c.id == ev.id {
            break c;
        }
        store.complete(c.id, "w").await.unwrap();
    };
    store.dead_letter(c2.id, "w", "gave up").await.unwrap();
    assert_eq!(
        store.get(c2.id).await.unwrap().status,
        OutboxStatus::DeadLetter
    );
    let far = store.claim("w", t + 10_000_000, 30).await.unwrap();
    assert!(far.map_or(true, |e| e.id != c2.id));
}

#[tokio::test]
async fn worker_handler_failure_retries_then_dead_letters_after_max_attempts() {
    let _g = SERIAL.lock().await;
    let (_o, app) = pools(8).await;
    let store = PgOutbox::new(app);
    let t = now_base() + 300_000;
    // An unknown topic always fails in the default handler.
    let ev = store.enqueue("no.such.topic", "{}", t).await.unwrap();
    let mut now = t;
    // Other pending events from earlier runs may be processed first, so drive the worker
    // until this event is dead-lettered, within a generous cap.
    for _ in 0..5_000 {
        if store.get(ev.id).await.unwrap().status == OutboxStatus::DeadLetter {
            break;
        }
        let _ = handle_once(&store, "w-x", now, 30, default_handler, 0.5).await;
        now += 10_000_000; // far enough for any backoff to elapse
    }
    let final_state = store.get(ev.id).await.unwrap();
    assert_eq!(final_state.status, OutboxStatus::DeadLetter);
    assert_eq!(final_state.attempts, MAX_ATTEMPTS);
    assert!(final_state.last_error.unwrap().contains("unknown topic"));
}
