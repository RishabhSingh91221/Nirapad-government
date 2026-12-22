//! Reply 6, item 7: the kill switch refuses the publish and publication routes. One test per scope
//! that these routes can see: global, component, dataset and unit. Lifting the stop restores the
//! route. Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).

#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{HeaderMap, Request, StatusCode},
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
use serde_json::{json, Value};
use tower::ServiceExt;

const NOW: i64 = 1_800_000_000;
static COUNTER: AtomicU32 = AtomicU32::new(0);
const BANNER: &str = "SHADOW MODE: not dispatched to any recipient";

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("{k} must be set for database tests"))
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

fn fresh_addr() -> SocketAddr {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst) + 1;
    format!("10.{}.{}.{}:4300", (n >> 16) & 255, (n >> 8) & 255, n & 255)
        .parse()
        .unwrap()
}

fn tag() -> String {
    format!(
        "{}{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    )
}

/// A live, MFA-verified session with the given roles. Returns (account id, bearer token).
async fn session_for(h: &Harness, roles: &[Role]) -> (i64, String) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let email = format!("pub{}{}@test.in", std::process::id(), n);
    let id = accounts::create(
        &h.state.auth.db,
        &email,
        "correct horse battery staple",
        roles,
    )
    .await
    .expect("account");
    let (token, th) = issue_token();
    let (csrf, _) = issue_token();
    sessions::create(
        &h.state.auth.db,
        id,
        &th,
        &csrf,
        true,
        NOW,
        DEFAULT_TTL_SECS,
        "test",
    )
    .await
    .unwrap();
    (id, token)
}

/// Records a fresh step-up bound to one route pattern. Consumed by one use.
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
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    let body = match body {
        Some(v) => {
            b = b.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let mut req = b.body(body).unwrap();
    req.extensions_mut().insert(ConnectInfo(fresh_addr()));
    let resp = app.clone().oneshot(req).await.expect("infallible");
    let status = resp.status();
    let bytes = hyper::body::to_bytes(resp.into_body()).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// A raw GET: status, headers and body bytes. `token` is None for an anonymous request.
async fn raw(app: &Router, uri: &str, token: Option<&str>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut b = Request::builder().method("GET").uri(uri);
    if let Some(t) = token {
        b = b.header("authorization", format!("Bearer {t}"));
    }
    let mut req = b.body(Body::empty()).unwrap();
    req.extensions_mut().insert(ConnectInfo(fresh_addr()));
    let resp = app.clone().oneshot(req).await.expect("infallible");
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = hyper::body::to_bytes(resp.into_body())
        .await
        .unwrap()
        .to_vec();
    (status, headers, bytes)
}

/// Owner connection for fixtures that the runtime role cannot write (geography).
fn owner() -> db::Db {
    db::pool(&env("TEST_MIGRATION_URL"), 2).expect("owner pool")
}

async fn licensed_source(h: &Harness) -> i64 {
    let (_, registrar) = session_for(h, &[Role::DomainAdmin]).await;
    let (_, reviewer) = session_for(h, &[Role::DomainAdmin]).await;
    let (status, source) = send(
        &h.app,
        "POST",
        "/v1/sources",
        &registrar,
        Some(json!({
            "code": format!("killswitch_source_{}", tag()),
            "kind": "file_drop",
            "stale_after_secs": 3600
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{source}");
    let source_id = source["id"].as_i64().unwrap();
    step_up(h, &reviewer, "POST /v1/sources/:id/license").await;
    let (status, review) = send(
        &h.app,
        "POST",
        &format!("/v1/sources/{source_id}/license"),
        &reviewer,
        Some(json!({
            "dataset_code": "water_level_readings",
            "license_ref": "LIC-TEST",
            "evidence_ref": "https://evidence.test/killswitch",
            "status": "approved"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{review}");
    source_id
}

/// A stop of one scope affects every test that publishes, so these tests run one at a time.
static STOPS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Uploads a water-level CSV with one row for `unit_code` and returns the upload id.
async fn upload(h: &Harness, token: &str, unit_code: &str) -> i64 {
    let csv = format!("unit_code,level_m,observed_on\n{unit_code},1.2,2024-06-01\n");
    let source_id = licensed_source(h).await;
    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        token,
        Some(json!({
            "filename": format!("ks{}.csv", tag()),
            "content_base64": STANDARD.encode(csv),
            "classification": "internal",
            "source_id": source_id,
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    body["id"].as_i64().expect("upload id")
}

/// Ingest publish of one upload, optionally with a coverage unit.
async fn ingest_publish(
    h: &Harness,
    publisher: &str,
    upload_id: i64,
    coverage_unit_id: Option<i64>,
) -> (StatusCode, Value) {
    step_up(h, publisher, "POST /v1/uploads/:id/review").await;
    let (review_status, review) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{upload_id}/review"),
        publisher,
        Some(json!({
            "decision": "approved",
            "reason": "verified killswitch fixture"
        })),
    )
    .await;
    assert_eq!(review_status, StatusCode::OK, "{review}");
    step_up(h, publisher, "POST /v1/uploads/:id/publish").await;
    let mut body = json!({ "dataset_code": "water_level_readings" });
    if let Some(unit) = coverage_unit_id {
        body["coverage_unit_id"] = json!(unit);
    }
    send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{upload_id}/publish"),
        publisher,
        Some(body),
    )
    .await
}

/// Engages a stop with a fresh step-up; returns the stop id.
async fn engage(h: &Harness, admin: &str, body: Value) -> i64 {
    step_up(h, admin, "POST /v1/killswitch").await;
    let (s, resp) = send(&h.app, "POST", "/v1/killswitch", admin, Some(body)).await;
    assert_eq!(s, StatusCode::OK, "{resp}");
    resp["id"].as_i64().expect("stop id")
}

/// Lifts a stop as a different administrator from the one who engaged it.
async fn lift(h: &Harness, other_admin: &str, stop_id: i64) {
    step_up(h, other_admin, "POST /v1/killswitch/:id/lift").await;
    let (s, resp) = send(
        &h.app,
        "POST",
        &format!("/v1/killswitch/{stop_id}/lift"),
        other_admin,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{resp}");
}

/// Creates a publication of a published version (the route under test for the global and
/// component scopes). Returns the status and the body.
async fn try_create(h: &Harness, admin: &str, version_no: i32) -> (StatusCode, Value) {
    step_up(h, admin, "POST /v1/reports/publications").await;
    send(
        &h.app,
        "POST",
        "/v1/reports/publications",
        admin,
        Some(json!({"dataset_code": "water_level_readings", "version_no": version_no})),
    )
    .await
}

#[tokio::test]
async fn a_global_stop_refuses_ingest_and_publication_routes_until_it_is_lifted() {
    let _guard = STOPS.lock().await;
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (_, other_admin) = session_for(&h, &[Role::Admin]).await;

    let stop = engage(
        &h,
        &admin,
        json!({"scope": "global", "reason": "incident review"}),
    )
    .await;

    let first = upload(&h, &uploader, &format!("G{}", tag())).await;
    let (s, body) = ingest_publish(&h, &publisher, first, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], json!("kill_switch_engaged"));

    lift(&h, &other_admin, stop).await;
    let (s, body) = ingest_publish(&h, &publisher, first, None).await;
    assert_eq!(s, StatusCode::OK, "after lifting, publish works: {body}");
    let version_no = body["version_no"].as_i64().unwrap() as i32;

    let stop = engage(&h, &admin, json!({"scope": "global", "reason": "again"})).await;
    let (s, body) = try_create(&h, &admin, version_no).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(
        body["code"],
        json!("kill_switch_engaged"),
        "publication create is refused"
    );
    lift(&h, &other_admin, stop).await;
}

#[tokio::test]
async fn a_component_stop_on_prativedan_refuses_publications_but_not_ingest() {
    let _guard = STOPS.lock().await;
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (_, other_admin) = session_for(&h, &[Role::Admin]).await;

    let base = upload(&h, &uploader, &format!("C{}", tag())).await;
    let (s, body) = ingest_publish(&h, &publisher, base, None).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let version_no = body["version_no"].as_i64().unwrap() as i32;

    let stop = engage(
        &h,
        &admin,
        json!({"scope": "component", "component": "prativedan", "reason": "publication freeze"}),
    )
    .await;
    let (s, body) = try_create(&h, &admin, version_no).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], json!("kill_switch_engaged"));

    let next = upload(&h, &uploader, &format!("C2{}", tag())).await;
    let (s, body) = ingest_publish(&h, &publisher, next, None).await;
    assert_eq!(
        s,
        StatusCode::OK,
        "ingest is not under the prativedan stop: {body}"
    );
    lift(&h, &other_admin, stop).await;
}

#[tokio::test]
async fn a_dataset_stop_refuses_publishing_that_dataset() {
    let _guard = STOPS.lock().await;
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (_, other_admin) = session_for(&h, &[Role::Admin]).await;

    // The dataset must exist before a stop can name it by id.
    let base = upload(&h, &uploader, &format!("D{}", tag())).await;
    let (s, body) = ingest_publish(&h, &publisher, base, None).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let dataset_id: i64 = {
        let owner_db = owner();
        let c = owner_db.get().await.unwrap();
        c.query_one(
            "SELECT id FROM datasets WHERE code = 'water_level_readings'",
            &[],
        )
        .await
        .unwrap()
        .get(0)
    };

    let stop = engage(
        &h,
        &admin,
        json!({"scope": "dataset", "id": dataset_id, "reason": "dataset quarantine"}),
    )
    .await;
    let next = upload(&h, &uploader, &format!("D2{}", tag())).await;
    let (s, body) = ingest_publish(&h, &publisher, next, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], json!("kill_switch_engaged"));
    lift(&h, &other_admin, stop).await;

    let (s, body) = ingest_publish(&h, &publisher, next, None).await;
    assert_eq!(s, StatusCode::OK, "after lifting: {body}");
}

#[tokio::test]
async fn a_unit_stop_refuses_publishing_data_for_that_unit() {
    let _guard = STOPS.lock().await;
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (_, other_admin) = session_for(&h, &[Role::Admin]).await;

    let unit_id: i64 = {
        let owner_db = owner();
        let c = owner_db.get().await.unwrap();
        c.query_one(
            "INSERT INTO geo_units (code, name_en, level) VALUES ($1, 'Kill test unit', 'district') RETURNING id",
            &[&format!("KS-{}", tag())],
        )
        .await
        .unwrap()
        .get(0)
    };

    let stop = engage(
        &h,
        &admin,
        json!({"scope": "unit", "id": unit_id, "reason": "unit hold"}),
    )
    .await;
    let first = upload(&h, &uploader, &format!("U{}", tag())).await;
    let (s, body) = ingest_publish(&h, &publisher, first, Some(unit_id)).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], json!("kill_switch_engaged"));

    lift(&h, &other_admin, stop).await;
    let (s, body) = ingest_publish(&h, &publisher, first, Some(unit_id)).await;
    assert_eq!(s, StatusCode::OK, "after lifting: {body}");
}
