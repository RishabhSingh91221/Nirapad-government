//! Field sync on PostgreSQL: a replayed client id never creates a second row; devices are
//! bound to the account that registered them.
//! Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).

mod common_pg;

use std::sync::Arc;

use nirapad_server::sync::pg::PgSyncStore;
use nirapad_server::sync::{ItemStatus, ObservationIn, SyncError};
use serde_json::json;

use common_pg::*;

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn obs(client_id: &str, unit_id: i64) -> ObservationIn {
    ObservationIn {
        client_id: client_id.into(),
        unit_id,
        observed_at: 1_800_000_000,
        payload: json!({"depth_cm": 40, "client": client_id}),
    }
}

async fn device_row_id(app: &nirapad_server::db::Db, device_uuid: &str) -> i64 {
    app.get()
        .await
        .unwrap()
        .query_one(
            "SELECT id FROM mobile_devices WHERE device_uuid = $1",
            &[&device_uuid],
        )
        .await
        .unwrap()
        .get(0)
}

#[tokio::test]
async fn device_registration_is_idempotent_per_account() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = PgSyncStore::new(app);
    let uuid = format!("dev-{}", unique());
    let a = store
        .register_device(u[0], &uuid, "android", "1.0.0")
        .await
        .unwrap();
    let b = store
        .register_device(u[0], &uuid, "android", "1.0.1")
        .await
        .unwrap();
    assert_eq!(a.id, b.id, "same account and device uuid is one device");
    assert_eq!(b.app_version, "1.0.1");
    assert_eq!(
        store
            .register_device(u[0], &uuid, "web", "1")
            .await
            .unwrap_err(),
        SyncError::Invalid
    );
}

#[tokio::test]
async fn replayed_client_id_creates_no_second_row() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let unit_id = unit(&owner).await;
    let store = PgSyncStore::new(app.clone());
    let uuid = format!("dev-{}", unique());
    store
        .register_device(u[0], &uuid, "android", "1.0.0")
        .await
        .unwrap();
    let dev = device_row_id(&app, &uuid).await;

    let first = store
        .submit_observations(u[0], &uuid, &[obs("k1", unit_id), obs("k2", unit_id)])
        .await
        .unwrap();
    assert!(first.iter().all(|r| r.status == ItemStatus::Accepted));
    assert_eq!(store.observation_count(dev).await.unwrap(), 2);

    // The same batch again: every item is a duplicate and nothing new is stored.
    let replay = store
        .submit_observations(u[0], &uuid, &[obs("k1", unit_id), obs("k2", unit_id)])
        .await
        .unwrap();
    assert!(replay.iter().all(|r| r.status == ItemStatus::Duplicate));
    assert_eq!(
        store.observation_count(dev).await.unwrap(),
        2,
        "same key twice must not create two rows"
    );

    // A mixed batch stores only the new key.
    let mixed = store
        .submit_observations(u[0], &uuid, &[obs("k2", unit_id), obs("k3", unit_id)])
        .await
        .unwrap();
    assert_eq!(mixed[0].status, ItemStatus::Duplicate);
    assert_eq!(mixed[1].status, ItemStatus::Accepted);
    assert_eq!(store.observation_count(dev).await.unwrap(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_replays_of_one_key_store_it_once() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(16).await;
    let u = users(&owner, 1).await;
    let unit_id = unit(&owner).await;
    let store = Arc::new(PgSyncStore::new(app.clone()));
    let uuid = format!("dev-{}", unique());
    store
        .register_device(u[0], &uuid, "ios", "1.0.0")
        .await
        .unwrap();
    let dev = device_row_id(&app, &uuid).await;

    let mut tasks = Vec::new();
    for _ in 0..8 {
        let s = store.clone();
        let uuid = uuid.clone();
        let owner_id = u[0];
        tasks.push(tokio::spawn(async move {
            s.submit_observations(owner_id, &uuid, &[obs("same-key", unit_id)])
                .await
                .unwrap()
        }));
    }
    let mut accepted = 0;
    for t in tasks {
        accepted += t
            .await
            .unwrap()
            .iter()
            .filter(|r| r.status == ItemStatus::Accepted)
            .count();
    }
    assert_eq!(accepted, 1, "exactly one replica of the key is accepted");
    assert_eq!(store.observation_count(dev).await.unwrap(), 1);
}

#[tokio::test]
async fn device_belongs_to_the_account_that_registered_it() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 2).await;
    let unit_id = unit(&owner).await;
    let store = PgSyncStore::new(app.clone());
    let uuid = format!("dev-{}", unique());
    store
        .register_device(u[0], &uuid, "android", "1.0.0")
        .await
        .unwrap();
    let dev = device_row_id(&app, &uuid).await;
    assert_eq!(
        store
            .submit_observations(u[1], &uuid, &[obs("x", unit_id)])
            .await
            .unwrap_err(),
        SyncError::UnknownDevice
    );
    assert_eq!(store.observation_count(dev).await.unwrap(), 0);
}

#[tokio::test]
async fn unknown_unit_and_oversized_batch_are_refused() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = PgSyncStore::new(app);
    let uuid = format!("dev-{}", unique());
    store
        .register_device(u[0], &uuid, "android", "1.0.0")
        .await
        .unwrap();
    assert_eq!(
        store
            .submit_observations(u[0], &uuid, &[obs("u", i64::MAX - 1)])
            .await
            .unwrap_err(),
        SyncError::UnknownUnit
    );
    let many: Vec<ObservationIn> = (0..501).map(|i| obs(&format!("m{i}"), 1)).collect();
    assert_eq!(
        store
            .submit_observations(u[0], &uuid, &many)
            .await
            .unwrap_err(),
        SyncError::BatchTooLarge
    );
}
