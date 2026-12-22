//! PostgreSQL stores: round trip, not-found and the invariant each store guards.
//! Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).

mod common_pg;

use std::sync::Arc;

use nirapad_domain::classification::DataClass;
use nirapad_domain::hazard::{HazardState, ThresholdSet};
use nirapad_domain::index::{Component, WeightSet};
use nirapad_server::citizen::pg::PgCitizenStore;
use nirapad_server::citizen::service::{
    CitizenService, CitizenServiceError, CitizenStore, ModerationDecision,
};
use nirapad_server::hazard::pg::PgHazardStore;
use nirapad_server::hazard::service::{HazardService, HazardServiceError, HazardStore};
use nirapad_server::index_store::pg::PgIndexStore;
use nirapad_server::index_store::service::{IndexServiceError, IndexStore};
use nirapad_server::ingest::pg::PgIngestStore;
use nirapad_server::ingest::store::{IngestStore, IngestStoreError, StagedUpload, UploadStatus};
use nirapad_server::maps::package::{build_package_manifest, LayerProvenance, PackageStatus};
use nirapad_server::maps::pg::PgMapStore;
use nirapad_server::maps::store::{MapStore, MapStoreError};

use common_pg::*;

/// These tests change shared approval state (one approved set at a time), so they run in turn.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn ts(watch: f64) -> ThresholdSet {
    ThresholdSet {
        version: 0,
        watch,
        warning: 2.0,
        emergency: 3.0,
        hysteresis: 0.3,
    }
}

fn equal_weights() -> WeightSet {
    WeightSet {
        version: 0,
        weights: [
            (Component::ServiceAccess, 1.0 / 6.0),
            (Component::HazardExposure, 1.0 / 6.0),
            (Component::EnvironmentalQuality, 1.0 / 6.0),
            (Component::AgriculturalStability, 1.0 / 6.0),
            (Component::UrbanEnvironment, 1.0 / 6.0),
            (Component::ClimateVulnerability, 1.0 / 6.0),
        ],
    }
}

fn staged(uploader: i64, sha: &str, rows: usize) -> StagedUpload {
    StagedUpload {
        id: 0,
        uploader_id: uploader,
        source_id: None,
        filename: "w.csv".into(),
        content_sha256: sha.into(),
        byte_size: 42,
        status: UploadStatus::Staged,
        classification: DataClass::Internal,
        row_count: rows,
    }
}

// ---------- hazard ----------

#[tokio::test]
async fn hazard_round_trip_records_transition_with_evidence() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 2).await;
    let unit_id = unit(&owner).await;
    let store = PgHazardStore::new(app.clone());

    let v = store.propose_thresholds(ts(1.0), u[0]).await.unwrap();
    let approved = store.approve_thresholds(v.id, u[1]).await.unwrap();
    assert_eq!(
        approved.status,
        nirapad_server::hazard::service::ThresholdStatus::Approved
    );
    assert_eq!(store.latest_approved().await.unwrap().unwrap().id, v.id);

    let (from, to) = HazardService::evaluate(&store, unit_id, 2.5, 1000)
        .await
        .unwrap();
    assert_eq!((from, to), (HazardState::Normal, HazardState::Warning));
    let state = store.get_unit_state(unit_id).await.unwrap().unwrap();
    assert_eq!(state.state, HazardState::Warning);
    assert_eq!(state.updated_at, 1000);

    // Evidence keeps the inputs so the decision can be replayed.
    let c = app.get().await.unwrap();
    let ev: serde_json::Value = c
        .query_one(
            "SELECT evidence FROM hazard_transitions WHERE unit_id = $1 ORDER BY id DESC LIMIT 1",
            &[&unit_id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(ev["threshold_version"], serde_json::json!(v.id));
    assert_eq!(ev["level_m"], serde_json::json!(2.5));
}

#[tokio::test]
async fn hazard_not_found_and_proposer_cannot_approve() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = PgHazardStore::new(app);
    assert_eq!(
        store
            .approve_thresholds(i64::MAX - 1, u[0])
            .await
            .unwrap_err(),
        HazardServiceError::NotFound
    );
    let v = store.propose_thresholds(ts(1.0), u[0]).await.unwrap();
    assert_eq!(
        store.approve_thresholds(v.id, u[0]).await.unwrap_err(),
        HazardServiceError::ProposerExcluded
    );
    // An evaluation for a unit that does not exist is refused before any state is written.
    assert_eq!(
        HazardService::evaluate(&store, i64::MAX - 1, 1.0, 1)
            .await
            .unwrap_err(),
        HazardServiceError::NotFound
    );
}

#[tokio::test]
async fn hazard_concurrent_evaluations_do_not_lose_an_update() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 2).await;
    let unit_id = unit(&owner).await;
    let store = Arc::new(PgHazardStore::new(app.clone()));
    let v = store.propose_thresholds(ts(1.0), u[0]).await.unwrap();
    store.approve_thresholds(v.id, u[1]).await.unwrap();

    let (a, b) = (store.clone(), store.clone());
    let (r1, r2) = tokio::join!(
        tokio::spawn(async move { HazardService::evaluate(&*a, unit_id, 2.5, 1).await }),
        tokio::spawn(async move { HazardService::evaluate(&*b, unit_id, 2.5, 2).await }),
    );
    r1.unwrap().unwrap();
    r2.unwrap().unwrap();
    // Serialised: exactly one evaluation saw the unit as Normal. Without the unit lock both would.
    let c = app.get().await.unwrap();
    let from_normal: i64 = c
        .query_one(
            "SELECT COUNT(*) FROM hazard_transitions WHERE unit_id = $1 AND from_state = 'NORMAL'",
            &[&unit_id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(from_normal, 1);
}

// ---------- index ----------

#[tokio::test]
async fn index_round_trip_and_single_approved_version() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 2).await;
    let store = PgIndexStore::new(app.clone());
    let v = store.create_version(equal_weights(), u[0]).await.unwrap();
    let got = store.approve_version(v.version, u[1]).await.unwrap();
    assert_eq!(got.approved_by, Some(u[1]));
    assert_eq!(
        store.latest_approved().await.unwrap().unwrap().version,
        v.version
    );
    let c = app.get().await.unwrap();
    let approved: i64 = c
        .query_one(
            "SELECT COUNT(*) FROM index_versions WHERE status = 'approved'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(approved, 1, "exactly one approved version at any time");
}

#[tokio::test]
async fn index_not_found_and_proposer_excluded() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 1).await;
    let store = PgIndexStore::new(app);
    assert_eq!(
        store.approve_version(i64::MAX - 1, u[0]).await.unwrap_err(),
        IndexServiceError::NotFound
    );
    let v = store.create_version(equal_weights(), u[0]).await.unwrap();
    assert_eq!(
        store.approve_version(v.version, u[0]).await.unwrap_err(),
        IndexServiceError::ProposerExcluded
    );
}

// ---------- ingest ----------

#[tokio::test]
async fn ingest_round_trip_duplicate_checksum_and_single_publish() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 2).await;
    let store = PgIngestStore::new(app);
    let sha = format!("sha-{}", unique());
    let created = store.create_upload(staged(u[0], &sha, 5)).await.unwrap();
    let got = store.get_upload(created.id).await.unwrap();
    assert_eq!(got.content_sha256, sha);
    assert_eq!(got.row_count, 5);
    assert_eq!(got.status, UploadStatus::Staged);

    assert_eq!(
        store
            .create_upload(staged(u[0], &sha, 5))
            .await
            .unwrap_err(),
        IngestStoreError::DuplicateChecksum
    );
    assert_eq!(
        store.get_upload(i64::MAX - 1).await.unwrap_err(),
        IngestStoreError::NotFound
    );

    // Compare-and-set: the second publisher finds the status already moved.
    assert!(store
        .transition_from(
            created.id,
            &[UploadStatus::Staged, UploadStatus::Validated],
            UploadStatus::Published
        )
        .await
        .unwrap());
    assert!(!store
        .transition_from(
            created.id,
            &[UploadStatus::Staged, UploadStatus::Validated],
            UploadStatus::Published
        )
        .await
        .unwrap());
}

// ---------- citizen ----------

#[tokio::test]
async fn citizen_round_trip_list_and_single_decision() {
    let _g = SERIAL.lock().await;
    let (owner, app) = pools(8).await;
    let u = users(&owner, 2).await;
    let unit_id = unit(&owner).await;
    let store = PgCitizenStore::new(app);
    let r = CitizenService::submit(&store, u[0], unit_id, "flood", "seen water", 50)
        .await
        .unwrap();
    assert!(!r.review_priority);
    assert_eq!(store.get(r.id).await.unwrap().body, "seen water");
    let mine = store.list_for_user(u[0]).await.unwrap();
    assert!(mine.iter().any(|x| x.id == r.id));
    assert!(store
        .list_for_user(u[1])
        .await
        .unwrap()
        .iter()
        .all(|x| x.user_id == u[1]));

    let decided = store
        .decide(r.id, ModerationDecision::Accepted)
        .await
        .unwrap();
    assert_eq!(decided.decision, Some(ModerationDecision::Accepted));
    assert_eq!(
        store
            .decide(r.id, ModerationDecision::Rejected)
            .await
            .unwrap_err(),
        CitizenServiceError::AlreadyDecided
    );
    assert_eq!(
        store.get(i64::MAX - 1).await.unwrap_err(),
        CitizenServiceError::NotFound
    );
    assert_eq!(
        CitizenService::submit(&store, u[0], unit_id, "flood", "  ", 50)
            .await
            .unwrap_err(),
        CitizenServiceError::EmptyBody
    );
}

// ---------- maps ----------

fn layers() -> Vec<LayerProvenance> {
    vec![LayerProvenance {
        layer_id: "hazard".into(),
        source_dataset_version: 1,
        data_timestamp_unix: 0,
        crs: "EPSG:4326".into(),
        legend: "h".into(),
        no_data_treatment: "hatched".into(),
    }]
}

#[tokio::test]
async fn maps_round_trip_duplicate_and_single_publish() {
    let _g = SERIAL.lock().await;
    let (_owner, app) = pools(8).await;
    let store = PgMapStore::new(app);
    let pid = format!("pkg-{}", unique());
    let m = build_package_manifest(&pid, "D1", layers(), "commit", 1000, 3600, true).unwrap();
    let pkg = store.create(m.clone()).await.unwrap();
    assert_eq!(
        store.get(pkg.id).await.unwrap().manifest.content_sha256,
        m.content_sha256
    );
    assert_eq!(store.create(m).await.unwrap_err(), MapStoreError::Duplicate);

    let published = store.publish(pkg.id).await.unwrap();
    assert_eq!(published.manifest.status, PackageStatus::Published);
    assert_eq!(
        store.publish(pkg.id).await.unwrap_err(),
        MapStoreError::AlreadyPublished
    );
    assert_eq!(
        store.get(i64::MAX - 1).await.unwrap_err(),
        MapStoreError::NotFound
    );
}
