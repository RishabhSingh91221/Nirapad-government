//! Runs the real `nirapad-worker` binary against the shared database and checks that the
//! outbox event it was given is completed by it.
//! Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).

mod common_pg;

use common_pg::*;
use nirapad_server::outbox::store::{OutboxStatus, OutboxStore};
use nirapad_server::outbox::PgOutbox;

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn worker_binary_completes_a_claimable_event() {
    let _g = SERIAL.lock().await;
    let (_o, app) = pools(4).await;
    let store = PgOutbox::new(app);
    // Event due now in real time, so the worker's clock can claim it.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let ev = store
        .enqueue(
            "hazard.transitioned",
            &format!(r#"{{"run":"{}"}}"#, unique()),
            now,
        )
        .await
        .unwrap();

    let status = std::process::Command::new(env!("CARGO_BIN_EXE_nirapad-worker"))
        .env("DATABASE_URL", env("TEST_DATABASE_URL"))
        .env("WORKER_ONCE", "1")
        .env("WORKER_ID", "bin-test")
        .status()
        .expect("worker runs");
    assert!(status.success());
    assert_eq!(
        store.get(ev.id).await.unwrap().status,
        OutboxStatus::Completed
    );
}
