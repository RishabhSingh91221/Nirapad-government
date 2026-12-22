//! Kill switch on PostgreSQL (migration 0025). Requires TEST_MIGRATION_URL and TEST_DATABASE_URL.

use nirapad_domain::killswitch::{KillSwitchError, StopScope, Target};
use nirapad_server::db;
use nirapad_server::killswitch::pg::{KillStoreError, PgKillSwitchStore};

const T0: i64 = 1_800_000_000;

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("{k} must be set for database tests"))
}

fn target(component: &str) -> Target {
    Target {
        component: component.into(),
        dataset: None,
        unit: None,
        device: None,
    }
}

/// The kill switch table is shared by every test in the database. These tests run one at a time and
/// start from a state with no active stops, so one test's stop cannot change another's answer.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn fixture() -> (
    PgKillSwitchStore,
    i64,
    i64,
    tokio::sync::MutexGuard<'static, ()>,
) {
    let guard = SERIAL.lock().await;
    db::migrate(&env("TEST_MIGRATION_URL"))
        .await
        .expect("migrations");
    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let app = db::pool(&env("TEST_DATABASE_URL"), 8).unwrap();
    let tag = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let c = owner.get().await.unwrap();
    let mut ids = Vec::new();
    for i in 0..2 {
        let row = c
            .query_one(
                "INSERT INTO users (email, password_hash) VALUES ($1, 'x') RETURNING id",
                &[&format!("kill-{tag}-{i}@test.invalid")],
            )
            .await
            .unwrap();
        ids.push(row.get::<_, i64>(0));
    }
    let store = PgKillSwitchStore::new(app);
    // Lift stops left active by earlier runs. The lifter is a fresh account, so it is never their engager.
    for stop in store
        .stops()
        .await
        .unwrap()
        .into_iter()
        .filter(|s| s.is_active())
    {
        let _ = store.lift(stop.id, ids[1], T0).await;
    }
    (store, ids[0], ids[1], guard)
}

#[tokio::test]
async fn stop_blocks_then_another_person_lifts_and_the_record_stays() {
    let (store, engager, lifter, _g) = fixture().await;
    let id = store
        .engage(
            StopScope::Component("uploads".into()),
            engager,
            "bad feed",
            T0,
        )
        .await
        .unwrap();
    assert!(store.check(&target("uploads")).await.is_err());
    assert_eq!(store.check(&target("maps")).await, Ok(()));

    store.lift(id, lifter, T0 + 60).await.unwrap();
    assert_eq!(store.check(&target("uploads")).await, Ok(()));

    let stops = store.stops().await.unwrap();
    let stop = stops.iter().find(|s| s.id == id).unwrap();
    assert_eq!(stop.engaged_by, engager);
    assert_eq!(stop.lifted_by, Some(lifter));
    assert_eq!(stop.lifted_at, Some(T0 + 60));
}

#[tokio::test]
async fn nobody_lifts_their_own_stop() {
    let (store, engager, _, _g) = fixture().await;
    // Component scope on purpose: the table is shared by every test, and a global stop left active
    // here would block the other tests' targets.
    let id = store
        .engage(
            StopScope::Component("self-lift-check".into()),
            engager,
            "incident",
            T0,
        )
        .await
        .unwrap();
    let err = store.lift(id, engager, T0 + 1).await.unwrap_err();
    assert_eq!(err, KillStoreError::Rule(KillSwitchError::SelfLift));
    assert!(store.check(&target("self-lift-check")).await.is_err());
}

#[tokio::test]
async fn dispatch_is_refused_and_stop_rows_cannot_be_deleted_or_rewritten() {
    let (store, engager, _, _g) = fixture().await;
    assert_eq!(
        store.check(&target("dispatch")).await,
        Err(KillStoreError::Rule(KillSwitchError::DispatchNotPermitted))
    );
    let id = store
        .engage(StopScope::Dataset(77), engager, "quarantine", T0)
        .await
        .unwrap();

    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let c = owner.get().await.unwrap();
    let del = c
        .execute("DELETE FROM kill_stops WHERE id = $1", &[&id])
        .await
        .expect_err("delete must be refused");
    assert!(del.to_string().contains("never deleted"), "{del}");
    let rewrite = c
        .execute(
            "UPDATE kill_stops SET reason = 'changed' WHERE id = $1",
            &[&id],
        )
        .await
        .expect_err("rewrite must be refused");
    assert!(
        rewrite.to_string().contains("only the lift fields"),
        "{rewrite}"
    );
}

#[tokio::test]
async fn lifted_stop_is_final() {
    let (store, engager, lifter, _g) = fixture().await;
    let id = store
        .engage(StopScope::Unit(12), engager, "boundary", T0)
        .await
        .unwrap();
    store.lift(id, lifter, T0 + 5).await.unwrap();
    let err = store.lift(id, lifter, T0 + 6).await.unwrap_err();
    assert_eq!(err, KillStoreError::Rule(KillSwitchError::AlreadyLifted));
}
