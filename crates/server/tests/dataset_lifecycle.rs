use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use nirapad_server::app::{build_router_with_state, AppState};
use nirapad_server::authz::Role;
use nirapad_server::clock::FixedClock;
use nirapad_server::db;
use nirapad_server::identity::accounts;
use nirapad_server::identity::session::{hash_token, issue_token};
use nirapad_server::identity::sessions;
use nirapad_server::identity::totp::TotpKey;
use nirapad_server::identity::DEFAULT_TTL_SECS;
use nirapad_server::ingest::pg::PgIngestStore;
use nirapad_server::ingest::store::{
    CommitVersion, IngestStore, IntakeSpec, RejectedRow, StagedUpload, UploadStatus,
};
use serde_json::{json, Value};
use sha2::Digest;
use tower::ServiceExt;

const NOW: i64 = 1_800_000_000;

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} must be set for database tests"))
}

struct Harness {
    app: Router,
    state: AppState,
}

async fn setup() -> Harness {
    db::migrate(&env("TEST_MIGRATION_URL"))
        .await
        .expect("migrations");
    let pool = db::pool(&env("TEST_DATABASE_URL"), 8).expect("pool");
    let key = TotpKey::from_base64(&STANDARD.encode([9u8; 32])).unwrap();
    let state = AppState::with_options(
        pool,
        Arc::new(FixedClock::new(NOW)),
        DEFAULT_TTL_SECS,
        vec!["127.0.0.1".into()],
        Some(key),
    );
    Harness {
        app: build_router_with_state(state.clone()),
        state,
    }
}

async fn session_for(h: &Harness, email: &str, role: Role) -> (i64, String) {
    let account_id = accounts::create(
        &h.state.auth.db,
        email,
        "correct horse battery staple",
        &[role],
    )
    .await
    .expect("account");
    let (token, token_hash) = issue_token();
    let (_, csrf_hash) = issue_token();
    sessions::create(
        &h.state.auth.db,
        account_id,
        &token_hash,
        &csrf_hash,
        true,
        NOW,
        DEFAULT_TTL_SECS,
        "test",
    )
    .await
    .unwrap();
    (account_id, token)
}

async fn step_up(h: &Harness, token: &str, action: &str) {
    let c = h.state.auth.db.get().await.unwrap();
    c.execute(
        "UPDATE sessions SET step_up_at = to_timestamp($2::bigint), step_up_action = $3
          WHERE token_hash = $1",
        &[&hash_token(token), &NOW, &action],
    )
    .await
    .unwrap();
}

async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    let body = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let mut request = builder.body(body).unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo("10.0.0.1:4200".parse::<SocketAddr>().unwrap()));
    let response = app.clone().oneshot(request).await.expect("infallible");
    let status = response.status();
    let bytes = hyper::body::to_bytes(response.into_body()).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn commit(
    store: &PgIngestStore,
    uploader_id: i64,
    publisher_id: i64,
    source_id: i64,
    dataset_code: &str,
    marker: &str,
) -> nirapad_server::ingest::store::VersionRecord {
    let upload = store
        .create_upload(StagedUpload {
            id: 0,
            uploader_id,
            source_id: Some(source_id),
            filename: format!("{marker}.csv"),
            content_sha256: format!("sha-{marker}-{source_id}-{uploader_id}"),
            byte_size: 32,
            status: UploadStatus::Staged,
            classification: nirapad_domain::classification::DataClass::Internal,
            row_count: 1,
        })
        .await
        .unwrap();
    store
        .stage_rows(
            upload.id,
            dataset_code,
            vec![(
                1,
                json!({"unit_code": marker, "observed_on": "2026-01-01", "level_m": "1.5"}),
            )],
        )
        .await
        .unwrap();
    store
        .record_upload_review(
            upload.id,
            publisher_id,
            "approved",
            "steward verified test import",
            NOW,
        )
        .await
        .unwrap();
    store
        .commit_version(CommitVersion {
            upload_id: upload.id,
            publisher_id,
            dataset_code: dataset_code.to_string(),
            schema_version: 1,
            coverage_unit_id: None,
            valid: None,
            zone: None,
            known_as_of: NOW,
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn dataset_schema_quarantine_lineage_and_active_version_lifecycle_work_end_to_end() {
    let h = setup().await;
    let test_id = std::process::id();
    let (admin_id, admin) = session_for(
        &h,
        &format!("lifecycle-admin-{test_id}@test.in"),
        Role::DomainAdmin,
    )
    .await;
    let (_, reviewer) = session_for(
        &h,
        &format!("lifecycle-reviewer-{test_id}@test.in"),
        Role::DomainAdmin,
    )
    .await;
    let (uploader_id, uploader) = session_for(
        &h,
        &format!("lifecycle-uploader-{test_id}@test.in"),
        Role::DataSteward,
    )
    .await;
    let (_, publisher) = session_for(
        &h,
        &format!("lifecycle-publisher-{test_id}@test.in"),
        Role::DataSteward,
    )
    .await;
    let store = PgIngestStore::new(h.state.auth.db.clone());
    let upstream = format!("source_{test_id}");
    let (status, source) = send(
        &h.app,
        "POST",
        "/v1/sources",
        &admin,
        Some(json!({
            "code": format!("lifecycle_source_{test_id}"),
            "kind": "file_drop",
            "stale_after_secs": 3600
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{source}");
    let source_id = source["id"].as_i64().unwrap();

    let unsupported_geojson = format!(
        r#"{{"type":"FeatureCollection","crs":{{"type":"name","properties":{{"name":"EPSG:32644"}}}},"features":[{{"type":"Feature","properties":{{"unit_code":"test_{test_id}"}},"geometry":{{"type":"Point","coordinates":[78.0,25.0]}}}}]}}"#
    );
    let (status, error) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        &uploader,
        Some(json!({
            "filename": "unsupported-crs.geojson",
            "content_base64": STANDARD.encode(unsupported_geojson.as_bytes()),
            "dataset_code": "geo_boundaries",
            "source_id": source_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");

    let boundary_geojson = format!(
        r#"{{"type":"FeatureCollection","features":[{{"type":"Feature","properties":{{"unit_code":"test_{test_id}"}},"geometry":{{"type":"Point","coordinates":[78.0,25.0]}}}},{{"type":"Feature","properties":{{"unit_code":"invalid_{test_id}"}},"geometry":{{"type":"Point","coordinates":[78.0,95.0]}}}}]}}"#
    );
    let (status, boundaries) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        &uploader,
        Some(json!({
            "filename": "boundaries.geojson",
            "content_base64": STANDARD.encode(boundary_geojson.as_bytes()),
            "dataset_code": "geo_boundaries",
            "source_id": source_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{boundaries}");
    assert_eq!(boundaries["accepted_rows"], json!(1));
    assert_eq!(boundaries["rejected_rows"], json!(1));
    let boundary_upload_id = boundaries["id"].as_i64().unwrap();
    let (status, quarantined) = send(
        &h.app,
        "GET",
        &format!("/v1/uploads/{boundary_upload_id}/quarantine"),
        &uploader,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{quarantined}");
    assert_eq!(quarantined["rows"].as_array().unwrap().len(), 1);
    assert!(quarantined["rows"][0]["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason == "geometry:InvalidCoordinates"));

    let csv = format!("unit_code,observed_on,level_m\ntest_{test_id},2026-01-01,1.5\n");
    let interrupted = store
        .create_upload_for_intake(
            StagedUpload {
                id: 0,
                uploader_id,
                source_id: Some(source_id),
                filename: "unreviewed.csv".into(),
                content_sha256: hex::encode(sha2::Sha256::digest(csv.as_bytes())),
                byte_size: csv.len(),
                status: UploadStatus::Staged,
                classification: nirapad_domain::classification::DataClass::Internal,
                row_count: 1,
            },
            IntakeSpec {
                dataset_code: "water_level_readings".into(),
                schema_version: 1,
                parser_version: "csv-v1".into(),
                raw_bytes: csv.as_bytes().to_vec(),
            },
        )
        .await
        .unwrap();
    let upload_request = json!({
        "filename": "unreviewed.csv",
        "content_base64": STANDARD.encode(csv.as_bytes()),
        "dataset_code": "water_level_readings",
        "source_id": source_id
    });
    let (status, staged) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        &uploader,
        Some(upload_request.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{staged}");
    assert_eq!(staged["id"], json!(interrupted.id));
    let (status, resumed) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        &uploader,
        Some(upload_request.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resumed}");
    assert_eq!(staged["id"], resumed["id"]);
    assert_eq!(staged["accepted_rows"], resumed["accepted_rows"]);
    let unreviewed_upload_id = staged["id"].as_i64().unwrap();
    let mut other_dataset_request = upload_request;
    other_dataset_request["dataset_code"] = json!("geo_boundaries");
    let (status, mismatch) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        &uploader,
        Some(other_dataset_request),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{mismatch}");
    step_up(&h, &uploader, "POST /v1/uploads/:id/review").await;
    let (status, self_review) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{unreviewed_upload_id}/review"),
        &uploader,
        Some(json!({
            "decision": "approved",
            "reason": "uploader cannot approve"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{self_review}");
    step_up(&h, &publisher, "POST /v1/uploads/:id/review").await;
    let (status, decision) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{unreviewed_upload_id}/review"),
        &publisher,
        Some(json!({
            "decision": "approved",
            "reason": "reviewed imported data"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decision}");
    assert_eq!(decision["decision"], json!("approved"));
    let (status, review_history) = send(
        &h.app,
        "GET",
        &format!("/v1/uploads/{unreviewed_upload_id}/reviews"),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{review_history}");
    assert_eq!(review_history.as_array().unwrap().len(), 1);
    assert_eq!(review_history[0]["decision"], json!("approved"));
    step_up(&h, &publisher, "POST /v1/uploads/:id/publish").await;
    let (status, blocked) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{unreviewed_upload_id}/publish"),
        &publisher,
        Some(json!({"dataset_code": "water_level_readings"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{blocked}");
    assert_eq!(
        store.get_upload(unreviewed_upload_id).await.unwrap().status,
        UploadStatus::Validated,
        "an unlicensed upload remains validated and unpublished"
    );

    step_up(&h, &admin, "POST /v1/sources/:id/license").await;
    let (status, self_review) = send(
        &h.app,
        "POST",
        &format!("/v1/sources/{source_id}/license"),
        &admin,
        Some(json!({
            "dataset_code": upstream.clone(),
            "license_ref": "LIC-2026-A",
            "evidence_ref": "https://evidence.test/license-a",
            "status": "approved"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{self_review}");

    step_up(&h, &reviewer, "POST /v1/sources/:id/license").await;
    let (status, source_review) = send(
        &h.app,
        "POST",
        &format!("/v1/sources/{source_id}/license"),
        &reviewer,
        Some(json!({
            "dataset_code": upstream,
            "license_ref": "LIC-2026-A",
            "evidence_ref": "https://evidence.test/license-a",
            "status": "approved"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{source_review}");
    let upstream_license_id = source_review["id"].as_i64().unwrap();

    step_up(&h, &reviewer, "POST /v1/sources/:id/license").await;
    let (status, dataset_review) = send(
        &h.app,
        "POST",
        &format!("/v1/sources/{source_id}/license"),
        &reviewer,
        Some(json!({
            "dataset_code": "water_level_readings",
            "license_ref": "LIC-2026-B",
            "evidence_ref": "https://evidence.test/license-b",
            "status": "approved"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dataset_review}");
    let dataset_license_id = dataset_review["id"].as_i64().unwrap();

    let upstream_version = commit(
        &store,
        uploader_id,
        admin_id,
        source_id,
        &upstream,
        "source",
    )
    .await;
    assert_eq!(
        upstream_version.license_review_id,
        Some(upstream_license_id)
    );
    let c = h.state.auth.db.get().await.unwrap();
    c.execute(
        "INSERT INTO dataset_dependencies (upstream_code, downstream_code, created_by, created_at)
         VALUES ($1, 'water_level_readings', $2, $3)
         ON CONFLICT DO NOTHING",
        &[&upstream, &admin_id, &NOW],
    )
    .await
    .unwrap();

    let first = commit(
        &store,
        uploader_id,
        admin_id,
        source_id,
        "water_level_readings",
        "first",
    )
    .await;
    let second = commit(
        &store,
        uploader_id,
        admin_id,
        source_id,
        "water_level_readings",
        "second",
    )
    .await;
    assert!(second.version_no > first.version_no);
    assert_eq!(
        store.active_version("water_level_readings").await.unwrap(),
        Some(second.version_no)
    );

    let (status, schema) = send(
        &h.app,
        "GET",
        "/v1/datasets/water_level_readings/schema",
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{schema}");
    assert_eq!(schema["schema_version"], json!(1));
    assert_eq!(
        schema["definition"]["columns"][0]["name"],
        json!("unit_code")
    );

    let (status, lineage) = send(
        &h.app,
        "GET",
        &format!(
            "/v1/datasets/water_level_readings/versions/{}/lineage",
            second.version_no
        ),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lineage}");
    assert_eq!(lineage["source_upload_id"], json!(second.source_upload_id));
    assert_eq!(lineage["source_sha256"], json!(second.source_sha256));
    assert_eq!(lineage["source_id"], json!(source_id));
    assert_eq!(lineage["license_review_id"], json!(dataset_license_id));
    assert!(lineage["inputs"].as_array().unwrap().iter().any(|input| {
        input["dataset_code"] == json!(upstream)
            && input["version_no"] == json!(upstream_version.version_no)
    }));

    step_up(&h, &admin, "POST /v1/datasets/:code/active-version").await;
    let (status, rolled_back) = send(
        &h.app,
        "POST",
        "/v1/datasets/water_level_readings/active-version",
        &admin,
        Some(json!({
            "action": "rollback",
            "version_no": first.version_no,
            "reason": "restore reviewed version"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rolled_back}");
    assert_eq!(rolled_back["version_no"], json!(first.version_no));

    step_up(&h, &admin, "POST /v1/datasets/:code/active-version").await;
    let (status, withdrawn) = send(
        &h.app,
        "POST",
        "/v1/datasets/water_level_readings/active-version",
        &admin,
        Some(json!({
            "action": "withdraw",
            "reason": "withdraw pending review"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{withdrawn}");
    assert_eq!(withdrawn["status"], json!("withdrawn"));
    assert!(withdrawn["version_no"].is_null());

    let quarantined = store
        .create_upload(StagedUpload {
            id: 0,
            uploader_id,
            source_id: None,
            filename: "quarantine.csv".into(),
            content_sha256: format!("sha-quarantine-{}", std::process::id()),
            byte_size: 24,
            status: UploadStatus::Staged,
            classification: nirapad_domain::classification::DataClass::Internal,
            row_count: 1,
        })
        .await
        .unwrap();
    store
        .stage_batch(
            quarantined.id,
            "water_level_readings",
            1,
            Vec::new(),
            vec![RejectedRow {
                row_no: 1,
                payload: json!({"level_m": "invalid"}),
                reasons: vec!["level_m:InvalidNumber".into()],
            }],
        )
        .await
        .unwrap();
    let (status, quarantine) = send(
        &h.app,
        "GET",
        &format!("/v1/uploads/{}/quarantine", quarantined.id),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{quarantine}");
    assert_eq!(
        quarantine["rows"][0]["reasons"][0],
        json!("level_m:InvalidNumber")
    );
}

#[tokio::test]
async fn deterministic_replay_of_an_identical_import_stages_the_same_rows() {
    let h = setup().await;
    let test_id = std::process::id();
    let (_, uploader) = session_for(
        &h,
        &format!("replay-uploader-{test_id}@test.in"),
        Role::DataSteward,
    )
    .await;
    let store = PgIngestStore::new(h.state.auth.db.clone());
    let csv = format!("unit_code,observed_on,level_m\nreplay_{test_id},2026-01-01,1.5\n");
    let upload = store
        .create_upload_for_intake(
            StagedUpload {
                id: 0,
                uploader_id: 0,
                source_id: None,
                filename: "replay.csv".into(),
                content_sha256: hex::encode(sha2::Sha256::digest(csv.as_bytes())),
                byte_size: csv.len(),
                status: UploadStatus::Staged,
                classification: nirapad_domain::classification::DataClass::Internal,
                row_count: 1,
            },
            IntakeSpec {
                dataset_code: "water_level_readings".into(),
                schema_version: 1,
                parser_version: "csv-v1".into(),
                raw_bytes: csv.as_bytes().to_vec(),
            },
        )
        .await
        .unwrap();
    let before = store.staging_summary(upload.id).await.unwrap();
    assert!(before.is_none(), "nothing is staged until replay runs");
    let (first_status, first) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{}/replay", upload.id),
        &uploader,
        None,
    )
    .await;
    assert_eq!(first_status, StatusCode::OK, "{first}");
    let first_accepted = first["accepted_rows"].as_u64().unwrap();
    let first_rejected = first["rejected_rows"].as_u64().unwrap();
    assert_eq!(first["parser_version"], json!("csv-v1"));
    let (second_status, second) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{}/replay", upload.id),
        &uploader,
        None,
    )
    .await;
    assert_eq!(second_status, StatusCode::OK, "{second}");
    assert_eq!(second["accepted_rows"].as_u64().unwrap(), first_accepted);
    assert_eq!(second["rejected_rows"].as_u64().unwrap(), first_rejected);
    assert_eq!(second["parser_version"], json!("csv-v1"));
    let after = store.staging_summary(upload.id).await.unwrap().unwrap();
    assert_eq!(after.accepted_rows as u64, first_accepted);
    assert_eq!(after.rejected_rows as u64, first_rejected);
}
