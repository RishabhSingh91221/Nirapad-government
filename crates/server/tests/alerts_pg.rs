//! Shadow alerts on PostgreSQL: the two-person rule holds under concurrent approval.
//! Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).

use std::sync::Arc;

use nirapad_domain::alert::AlertState;
use nirapad_domain::hazard::HazardState;
use nirapad_server::alerts::pg::PgAlertStore;
use nirapad_server::alerts::service::{AlertService, AlertServiceError, AlertStore};
use nirapad_server::db;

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

struct Fixture {
    store: Arc<PgAlertStore>,
    unit_id: i64,
    requester: i64,
    approvers: Vec<i64>,
}

/// Creates one unit and a requester plus three approvers with unique codes.
async fn fixture() -> Fixture {
    db::migrate(&env("TEST_MIGRATION_URL"))
        .await
        .expect("migrations");
    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let app = db::pool(&env("TEST_DATABASE_URL"), 16).unwrap();
    let tag = unique();
    let c = owner.get().await.unwrap();
    let mut ids = Vec::new();
    for i in 0..4 {
        let row = c
            .query_one(
                "INSERT INTO users (email, password_hash) VALUES ($1, 'x') RETURNING id",
                &[&format!("alert-{tag}-{i}@test.invalid")],
            )
            .await
            .unwrap();
        ids.push(row.get::<_, i64>(0));
    }
    let unit = c
        .query_one(
            "INSERT INTO geo_units (code, name_en, level) VALUES ($1, 'Test unit', 'district') RETURNING id",
            &[&format!("ALERT-{tag}")],
        )
        .await
        .unwrap()
        .get::<_, i64>(0);
    Fixture {
        store: Arc::new(PgAlertStore::new(app)),
        unit_id: unit,
        requester: ids[0],
        approvers: ids[1..].to_vec(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_emergency_approvals_both_count_and_approve_once() {
    let f = fixture().await;
    for round in 0..20 {
        let alert =
            AlertService::create_draft(&*f.store, f.unit_id, HazardState::Emergency, f.requester)
                .await
                .unwrap();
        let (a, b) = (f.approvers[0], f.approvers[1]);
        let s1 = f.store.clone();
        let s2 = f.store.clone();
        let id = alert.id;
        let (r1, r2) = tokio::join!(
            tokio::spawn(async move { AlertService::approve(&*s1, id, a).await }),
            tokio::spawn(async move { AlertService::approve(&*s2, id, b).await }),
        );
        let r1 = r1.unwrap().expect("first approval accepted");
        let r2 = r2.unwrap().expect("second approval accepted");

        let approvers = f.store.approvers(id).await.unwrap();
        assert_eq!(
            approvers.len(),
            2,
            "round {round}: both approvals must be recorded"
        );
        assert!(approvers.contains(&a) && approvers.contains(&b));

        let approved_returns = [&r1, &r2]
            .iter()
            .filter(|x| x.state == AlertState::ApprovedShadow)
            .count();
        assert_eq!(
            approved_returns, 1,
            "round {round}: approval reached exactly once"
        );
        let final_state = f.store.get(id).await.unwrap().state;
        assert_eq!(
            final_state,
            AlertState::ApprovedShadow,
            "round {round}: final state"
        );
    }
}

#[tokio::test]
async fn requester_and_duplicate_approvals_are_refused_and_not_recorded() {
    let f = fixture().await;
    let alert =
        AlertService::create_draft(&*f.store, f.unit_id, HazardState::Emergency, f.requester)
            .await
            .unwrap();
    // The requester cannot approve their own alert.
    assert!(AlertService::approve(&*f.store, alert.id, f.requester)
        .await
        .is_err());
    // One approver, then the same approver again: the second must not count.
    AlertService::approve(&*f.store, alert.id, f.approvers[0])
        .await
        .unwrap();
    assert!(AlertService::approve(&*f.store, alert.id, f.approvers[0])
        .await
        .is_err());
    assert_eq!(
        f.store.approvers(alert.id).await.unwrap(),
        vec![f.approvers[0]]
    );
    assert_eq!(
        f.store.get(alert.id).await.unwrap().state,
        AlertState::PendingApproval
    );
}

#[tokio::test]
async fn approval_after_approved_is_refused() {
    let f = fixture().await;
    let alert = AlertService::create_draft(&*f.store, f.unit_id, HazardState::Warning, f.requester)
        .await
        .unwrap();
    AlertService::approve(&*f.store, alert.id, f.approvers[0])
        .await
        .unwrap();
    assert_eq!(
        AlertService::approve(&*f.store, alert.id, f.approvers[1])
            .await
            .unwrap_err(),
        AlertServiceError::NotPending
    );
    assert_eq!(
        f.store.approvers(alert.id).await.unwrap(),
        vec![f.approvers[0]]
    );
}

/// M2 at the database: a direct write of approved_shadow for an EMERGENCY alert with one approver
/// is refused by the trigger in migration 0023, even when the application path is bypassed.
#[tokio::test]
async fn database_refuses_emergency_approval_with_one_approver() {
    let f = fixture().await;
    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let c = owner.get().await.unwrap();
    let alert = AlertService::create_draft(
        f.store.as_ref(),
        f.unit_id,
        HazardState::Emergency,
        f.requester,
    )
    .await
    .unwrap();
    AlertService::approve(f.store.as_ref(), alert.id, f.approvers[0])
        .await
        .unwrap();
    let err = c
        .execute(
            "UPDATE alert_drafts SET state = 'approved_shadow' WHERE id = $1",
            &[&alert.id],
        )
        .await
        .expect_err("trigger must refuse");
    assert!(
        err.to_string().contains("needs 2 distinct approvers"),
        "{err}"
    );
    let row = c
        .query_one("SELECT state FROM alert_drafts WHERE id = $1", &[&alert.id])
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "pending_approval");
}
