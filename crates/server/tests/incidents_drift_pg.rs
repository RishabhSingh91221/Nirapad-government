//! Incidents and configuration drift on PostgreSQL. Requires TEST_MIGRATION_URL (owner) and
//! TEST_DATABASE_URL (runtime role).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use nirapad_server::authz::rbac::Role;
use nirapad_server::db;
use nirapad_server::drift::{DriftError, DriftService, PgDriftStore};
use nirapad_server::identity::accounts;
use nirapad_server::incidents::{
    IncidentError, IncidentService, PgIncidentStore, Severity, Status,
};

static N: AtomicU32 = AtomicU32::new(0);

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("{k} must be set for database tests"))
}

async fn setup() -> db::Db {
    db::migrate(&env("TEST_MIGRATION_URL"))
        .await
        .expect("migrations");
    db::pool(&env("TEST_DATABASE_URL"), 4).expect("pool")
}

async fn user(db: &db::Db) -> i64 {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let email = format!("ird{}{}@test.in", std::process::id(), n);
    accounts::create(db, &email, "correct horse battery staple", &[Role::Admin])
        .await
        .expect("account")
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn unique_env(tag: &str) -> String {
    format!(
        "{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    )
}

#[tokio::test]
async fn incident_lifecycle_persists_and_closure_needs_containment() {
    let db = setup().await;
    let (a, b) = (user(&db).await, user(&db).await);
    let incidents = IncidentService::new(Arc::new(PgIncidentStore::new(db.clone())));

    let inc = incidents
        .open("Gauge feed outage", Severity::High, b, a, 100)
        .await
        .unwrap();
    assert_eq!(inc.status, Status::Open);
    assert_eq!(
        incidents.close(inc.id, a, "evidence", 101).await,
        Err(IncidentError::InvalidTransition("open"))
    );

    let inc = incidents
        .contain(inc.id, a, "Feed paused", 102)
        .await
        .unwrap();
    assert_eq!(inc.status, Status::Contained);
    let inc = incidents
        .close(inc.id, a, "Feed resumed and verified", 103)
        .await
        .unwrap();
    assert_eq!(inc.status, Status::Closed);
    assert_eq!(inc.closed_by, Some(a));

    let events = incidents.events(inc.id).await.unwrap();
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, vec!["opened", "contained", "closed"]);
}

#[tokio::test]
async fn incident_timeline_cannot_be_edited_or_deleted_by_the_runtime_role() {
    let db = setup().await;
    let a = user(&db).await;
    let incidents = IncidentService::new(Arc::new(PgIncidentStore::new(db.clone())));
    let inc = incidents
        .open("Immutable timeline check", Severity::Low, a, a, 1)
        .await
        .unwrap();

    let c = db.get().await.unwrap();
    let upd = c
        .execute(
            "UPDATE incident_events SET note = 'edited' WHERE incident_id = $1",
            &[&inc.id],
        )
        .await;
    assert!(upd.is_err(), "UPDATE on incident_events must be refused");
    let del = c
        .execute(
            "DELETE FROM incident_events WHERE incident_id = $1",
            &[&inc.id],
        )
        .await;
    assert!(del.is_err(), "DELETE on incident_events must be refused");
}

#[tokio::test]
async fn incident_with_unknown_owner_is_refused() {
    let db = setup().await;
    let a = user(&db).await;
    let incidents = IncidentService::new(Arc::new(PgIncidentStore::new(db.clone())));
    assert_eq!(
        incidents
            .open("Orphan", Severity::Low, 999_999_999, a, 1)
            .await,
        Err(IncidentError::NotFound)
    );
}

#[tokio::test]
async fn drift_two_person_approval_and_incident_on_change() {
    let db = setup().await;
    let (proposer, approver) = (user(&db).await, user(&db).await);
    let incidents = IncidentService::new(Arc::new(PgIncidentStore::new(db.clone())));
    let drift = DriftService::new(Arc::new(PgDriftStore::new(db.clone())), incidents.clone());
    let environment = unique_env("pilot");

    let baseline = drift
        .propose(
            &environment,
            map(&[("tls", "on"), ("pool", "10")]),
            proposer,
            1,
        )
        .await
        .unwrap();
    assert_eq!(
        drift.approve(baseline.id, proposer, 2).await,
        Err(DriftError::SameApprover)
    );
    drift.approve(baseline.id, approver, 3).await.unwrap();

    let clean = drift
        .check(
            &environment,
            map(&[("tls", "on"), ("pool", "10")]),
            approver,
            4,
        )
        .await
        .unwrap();
    assert!(clean.ok);
    assert!(clean.incident_id.is_none());

    let drifted = drift
        .check(
            &environment,
            map(&[("tls", "off"), ("pool", "10")]),
            approver,
            5,
        )
        .await
        .unwrap();
    assert!(!drifted.ok);
    let incident_id = drifted.incident_id.expect("drift must open an incident");
    assert_eq!(
        incidents.get(incident_id).await.unwrap().severity,
        Severity::High
    );

    let history = drift.checks(&environment, 10).await.unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].check_id, drifted.check_id);
}

#[tokio::test]
async fn drift_checks_are_append_only_and_baselines_store_no_values() {
    let db = setup().await;
    let (proposer, approver) = (user(&db).await, user(&db).await);
    let incidents = IncidentService::new(Arc::new(PgIncidentStore::new(db.clone())));
    let drift = DriftService::new(Arc::new(PgDriftStore::new(db.clone())), incidents);
    let environment = unique_env("secret-check");

    let secret = "super-secret-database-password-value";
    let baseline = drift
        .propose(&environment, map(&[("db.password", secret)]), proposer, 1)
        .await
        .unwrap();
    drift.approve(baseline.id, approver, 2).await.unwrap();
    let report = drift
        .check(
            &environment,
            map(&[("db.password", "changed")]),
            approver,
            3,
        )
        .await
        .unwrap();
    assert!(!report.ok);

    let c = db.get().await.unwrap();
    let stored: String = c
        .query_one(
            "SELECT entries::text FROM config_baselines WHERE id = $1",
            &[&baseline.id],
        )
        .await
        .unwrap()
        .get(0);
    assert!(
        !stored.contains(secret),
        "the configuration value must never be stored"
    );

    let upd = c
        .execute(
            "UPDATE drift_checks SET ok = true WHERE environment = $1",
            &[&environment],
        )
        .await;
    assert!(upd.is_err(), "drift checks must be append-only");
}
