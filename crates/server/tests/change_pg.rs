//! Change requests on PostgreSQL (migration 0024): the lifecycle persists, the rules hold, and
//! the event history is append-only. Requires TEST_MIGRATION_URL and TEST_DATABASE_URL.

use nirapad_domain::change::{ChangeError, ChangeState, RiskClass};
use nirapad_server::change::pg::{ChangeStoreError, Command, PgChangeStore};
use nirapad_server::db;

const DAY: i64 = 86_400;
const T0: i64 = 1_800_000_000;

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("{k} must be set for database tests"))
}

fn unique() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

/// Returns (store, requester, approvers) with fresh accounts.
async fn fixture() -> (PgChangeStore, i64, Vec<i64>) {
    db::migrate(&env("TEST_MIGRATION_URL"))
        .await
        .expect("migrations");
    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let app = db::pool(&env("TEST_DATABASE_URL"), 8).unwrap();
    let tag = unique();
    let c = owner.get().await.unwrap();
    let mut ids = Vec::new();
    for i in 0..3 {
        let row = c
            .query_one(
                "INSERT INTO users (email, password_hash) VALUES ($1, 'x') RETURNING id",
                &[&format!("change-{tag}-{i}@test.invalid")],
            )
            .await
            .unwrap();
        ids.push(row.get::<_, i64>(0));
    }
    (PgChangeStore::new(app), ids[0], ids[1..].to_vec())
}

#[tokio::test]
async fn standard_change_runs_its_whole_lifecycle_and_persists_it() {
    let (store, requester, approvers) = fixture().await;
    let id = store
        .propose(requester, RiskClass::Standard, T0, 7 * DAY)
        .await
        .unwrap();
    store
        .act(id, approvers[0], Command::Approve, T0 + 60)
        .await
        .unwrap();
    store
        .act(id, approvers[0], Command::Schedule(T0 + 3600), T0 + 120)
        .await
        .unwrap();
    store
        .act(id, approvers[0], Command::Apply, T0 + 3600)
        .await
        .unwrap();
    store
        .act(id, approvers[0], Command::Verify(true), T0 + 3700)
        .await
        .unwrap();

    let req = store.get(id).await.unwrap();
    assert_eq!(req.state, ChangeState::Verified);
    assert_eq!(req.approvers, vec![approvers[0]]);
    assert_eq!(req.last_verify_ok, Some(true));
    let states: Vec<ChangeState> = req.history.iter().map(|h| h.state).collect();
    assert_eq!(
        states,
        vec![
            ChangeState::Proposed,
            ChangeState::Approved,
            ChangeState::Scheduled,
            ChangeState::Applied,
            ChangeState::Verified,
        ]
    );
}

#[tokio::test]
async fn requester_cannot_approve_and_nothing_is_written() {
    let (store, requester, _) = fixture().await;
    let id = store
        .propose(requester, RiskClass::Low, T0, DAY)
        .await
        .unwrap();
    let err = store
        .act(id, requester, Command::Approve, T0 + 10)
        .await
        .unwrap_err();
    assert_eq!(
        err,
        ChangeStoreError::Rule(ChangeError::RequesterCannotApprove)
    );
    let req = store.get(id).await.unwrap();
    assert_eq!(req.state, ChangeState::Proposed);
    assert!(req.approvers.is_empty());
    assert_eq!(req.history.len(), 1);
}

#[tokio::test]
async fn high_risk_needs_two_distinct_approvers_in_storage() {
    let (store, requester, approvers) = fixture().await;
    let id = store
        .propose(requester, RiskClass::High, T0, 7 * DAY)
        .await
        .unwrap();
    let first = store
        .act(id, approvers[0], Command::Approve, T0 + 10)
        .await
        .unwrap();
    assert_eq!(first.state, ChangeState::Proposed);
    let dup = store
        .act(id, approvers[0], Command::Approve, T0 + 20)
        .await
        .unwrap_err();
    assert_eq!(dup, ChangeStoreError::Rule(ChangeError::DuplicateApprover));
    let second = store
        .act(id, approvers[1], Command::Approve, T0 + 30)
        .await
        .unwrap();
    assert_eq!(second.state, ChangeState::Approved);
    assert_eq!(second.approvers, vec![approvers[0], approvers[1]]);
}

#[tokio::test]
async fn expiry_is_persisted_even_though_the_approval_is_refused() {
    let (store, requester, approvers) = fixture().await;
    let id = store
        .propose(requester, RiskClass::Low, T0, 10)
        .await
        .unwrap();
    let err = store
        .act(id, approvers[0], Command::Approve, T0 + 10)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        ChangeStoreError::Rule(ChangeError::Expired(_))
    ));
    let req = store.get(id).await.unwrap();
    assert_eq!(req.state, ChangeState::Expired);
    assert_eq!(req.history.last().unwrap().state, ChangeState::Expired);
}

#[tokio::test]
async fn rollback_keeps_the_applied_record_in_history() {
    let (store, requester, approvers) = fixture().await;
    let id = store
        .propose(requester, RiskClass::Low, T0, 7 * DAY)
        .await
        .unwrap();
    store
        .act(id, approvers[0], Command::Approve, T0 + 10)
        .await
        .unwrap();
    store
        .act(id, approvers[0], Command::Schedule(T0 + 20), T0 + 15)
        .await
        .unwrap();
    store
        .act(id, approvers[0], Command::Apply, T0 + 20)
        .await
        .unwrap();
    store
        .act(id, approvers[0], Command::Verify(false), T0 + 30)
        .await
        .unwrap();
    store
        .act(id, requester, Command::Rollback, T0 + 40)
        .await
        .unwrap();
    let req = store.get(id).await.unwrap();
    assert_eq!(req.state, ChangeState::RolledBack);
    assert!(req.history.iter().any(|h| h.state == ChangeState::Applied));
}

#[tokio::test]
async fn database_refuses_update_and_delete_of_change_events() {
    let (store, requester, _) = fixture().await;
    let id = store
        .propose(requester, RiskClass::Low, T0, DAY)
        .await
        .unwrap();
    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let c = owner.get().await.unwrap();
    let upd = c
        .execute(
            "UPDATE change_events SET actor_id = actor_id WHERE change_id = $1",
            &[&id],
        )
        .await
        .expect_err("update must be refused");
    assert!(upd.to_string().contains("append-only"), "{upd}");
    let del = c
        .execute("DELETE FROM change_events WHERE change_id = $1", &[&id])
        .await
        .expect_err("delete must be refused");
    assert!(del.to_string().contains("append-only"), "{del}");
}
