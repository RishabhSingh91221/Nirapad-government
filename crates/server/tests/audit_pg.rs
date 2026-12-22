//! Audit chain on PostgreSQL: concurrent appends keep one valid chain; an edit is detected.
//! Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).

use std::sync::Arc;

use nirapad_server::audit::{AuditStore, PgAuditStore};
use nirapad_server::db;

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("{k} must be set for database tests"))
}

/// The tests share one table. Each holds this lock, so a tampered row never reaches another test.
static TABLE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn store() -> (Arc<PgAuditStore>, db::Db) {
    db::migrate(&env("TEST_MIGRATION_URL"))
        .await
        .expect("migrations");
    let app = db::pool(&env("TEST_DATABASE_URL"), 16).expect("app pool");
    (Arc::new(PgAuditStore::new(app.clone())), app)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_appends_keep_one_valid_chain() {
    let _guard = TABLE.lock().await;
    let (store, _) = store().await;
    let before = store.len().await.unwrap();
    let mut handles = Vec::new();
    for i in 0..25 {
        let s = store.clone();
        handles.push(tokio::spawn(async move {
            s.append(
                "account:1",
                "test.concurrent",
                "{}",
                &format!("c{i}"),
                1_800_000_000 + i,
            )
            .await
            .unwrap()
        }));
    }
    let mut seqs = Vec::new();
    for h in handles {
        seqs.push(h.await.unwrap().event.seq);
    }
    seqs.sort_unstable();
    seqs.dedup();
    assert_eq!(
        seqs.len(),
        25,
        "every concurrent append gets its own sequence number"
    );
    assert_eq!(store.len().await.unwrap(), before + 25);
    store
        .verify()
        .await
        .expect("chain must verify after concurrent appends");
}

#[tokio::test]
async fn edited_row_breaks_verification() {
    let _guard = TABLE.lock().await;
    let (store, _) = store().await;
    store
        .append("account:1", "test.tamper", "{\"a\":1}", "t1", 1_800_000_100)
        .await
        .unwrap();
    store.verify().await.expect("valid before tampering");

    // The table refuses changes by trigger. An attacker with owner access could disable that
    // trigger, so simulate exactly that and check that the chain still catches the edit.
    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let c = owner.get().await.unwrap();
    c.batch_execute("ALTER TABLE audit_events DISABLE TRIGGER USER")
        .await
        .unwrap();
    let n = c
        .execute(
            "UPDATE audit_events SET detail = '{\"a\":2}' WHERE id = (SELECT max(id) FROM audit_events)",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert!(store.verify().await.is_err(), "edit must be detected");

    // Put it back so later tests see a valid chain, then restore the trigger.
    c.execute(
        "UPDATE audit_events SET detail = '{\"a\":1}' WHERE id = (SELECT max(id) FROM audit_events)",
        &[],
    )
    .await
    .unwrap();
    c.batch_execute("ALTER TABLE audit_events ENABLE TRIGGER USER")
        .await
        .unwrap();
    store.verify().await.expect("restored");
}

#[tokio::test]
async fn runtime_role_cannot_update_or_delete_audit_rows() {
    let _guard = TABLE.lock().await;
    let (_, app) = store().await;
    let c = app.get().await.unwrap();
    assert!(c.execute("DELETE FROM audit_events", &[]).await.is_err());
    assert!(c
        .execute("UPDATE audit_events SET detail = 'x'", &[])
        .await
        .is_err());
}
