//! Reply 6, item 1: publication approval. A publication is created as a draft and becomes
//! published only through a second approver with a fresh step-up, never the creator. Exports
//! are refused until publication. The database trigger (migration 0030) refuses the same
//! cases even when the route is bypassed, and the status events are append-only.
//! Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).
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
            "code": format!("approval_source_{}", tag()),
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
            "evidence_ref": "https://evidence.test/approval",
            "status": "approved"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{review}");
    source_id
}

/// Publishes a water-level version with the given unit counts. The uploader and the publisher are
/// different accounts (two-person rule). Returns the version number.
async fn seed(
    h: &Harness,
    uploader: &str,
    publisher: &str,
    classification: &str,
    units: &[(&str, usize)],
) -> (i32, Value) {
    let mut csv = String::from("unit_code,level_m,observed_on\n");
    for (unit, n) in units {
        for _ in 0..*n {
            csv.push_str(&format!("{unit},1.2,2024-06-01\n"));
        }
    }
    let source_id = licensed_source(h).await;
    let (s, up) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        uploader,
        Some(json!({
            "filename": format!("pub{}.csv", tag()),
            "content_base64": STANDARD.encode(csv),
            "classification": classification,
            "source_id": source_id,
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{up}");
    let id = up["id"].as_i64().unwrap();
    step_up(h, publisher, "POST /v1/uploads/:id/review").await;
    let (review_status, review) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{id}/review"),
        publisher,
        Some(json!({
            "decision": "approved",
            "reason": "verified publication fixture"
        })),
    )
    .await;
    assert_eq!(review_status, StatusCode::OK, "{review}");
    step_up(h, publisher, "POST /v1/uploads/:id/publish").await;
    let (s, published) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{id}/publish"),
        publisher,
        Some(json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{published}");
    let version = published["version_no"].as_i64().unwrap() as i32;
    (version, published)
}

async fn create_publication(
    h: &Harness,
    token: &str,
    dataset_version: i32,
    threshold: Option<u32>,
) -> (StatusCode, Value) {
    step_up(h, token, "POST /v1/reports/publications").await;
    let mut body = json!({"dataset_code": "water_level_readings", "version_no": dataset_version});
    if let Some(t) = threshold {
        body["threshold"] = json!(t);
    }
    send(
        &h.app,
        "POST",
        "/v1/reports/publications",
        token,
        Some(body),
    )
    .await
}

/// A second approver publishes a draft (two-person rule). The approver is never the creator.
async fn publish_publication(h: &Harness, approver: &str, id: i64) {
    step_up(h, approver, "POST /v1/reports/publications/:id/publish").await;
    let (s, body) = send(
        &h.app,
        "POST",
        &format!("/v1/reports/publications/{id}/publish"),
        approver,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["status"], json!("published"));
}

#[tokio::test]
async fn a_new_publication_is_a_draft_and_exports_are_refused_until_it_is_published() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let t = tag();
    let units = [(format!("P{t}"), 9usize), (format!("Q{t}"), 12usize)];
    let borrowed: Vec<(&str, usize)> = units.iter().map(|(u, n)| (u.as_str(), *n)).collect();
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &borrowed).await;

    let (s, created) = create_publication(&h, &admin, version, None).await;
    assert_eq!(s, StatusCode::OK, "{created}");
    assert_eq!(created["status"], json!("draft"));
    assert_eq!(created["published_by"], Value::Null);
    let id = created["id"].as_i64().unwrap();

    for ext in ["xlsx", "pdf", "geojson"] {
        let (s, _, _) = raw_get(&h, &format!("/v1/reports/publications/{id}/{ext}"), &admin).await;
        assert_eq!(
            s,
            StatusCode::CONFLICT,
            "a draft cannot be exported as {ext}"
        );
    }
}

#[tokio::test]
async fn the_creator_cannot_publish_their_own_draft() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let t = tag();
    let units = [(format!("S{t}"), 9usize)];
    let borrowed: Vec<(&str, usize)> = units.iter().map(|(u, n)| (u.as_str(), *n)).collect();
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &borrowed).await;
    let (_, created) = create_publication(&h, &admin, version, None).await;
    let id = created["id"].as_i64().unwrap();

    step_up(&h, &admin, "POST /v1/reports/publications/:id/publish").await;
    let (s, body) = send(
        &h.app,
        "POST",
        &format!("/v1/reports/publications/{id}/publish"),
        &admin,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], json!("two_person_required"));

    let (_, stored) = send(
        &h.app,
        "GET",
        &format!("/v1/reports/publications/{id}"),
        &admin,
        None,
    )
    .await;
    assert_eq!(
        stored["status"],
        json!("draft"),
        "the refusal leaves the draft as it was"
    );
}

#[tokio::test]
async fn publishing_needs_a_fresh_step_up_and_an_export_role() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (_, viewer) = session_for(&h, &[Role::Viewer]).await;
    let t = tag();
    let units = [(format!("T{t}"), 9usize)];
    let borrowed: Vec<(&str, usize)> = units.iter().map(|(u, n)| (u.as_str(), *n)).collect();
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &borrowed).await;
    let (_, created) = create_publication(&h, &admin, version, None).await;
    let id = created["id"].as_i64().unwrap();
    let path = format!("/v1/reports/publications/{id}/publish");

    // No step-up: refused with step_up_required.
    let (s, body) = send(&h.app, "POST", &path, &publisher, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], json!("step_up_required"));

    // A viewer is refused by role, even with a step-up.
    step_up(&h, &viewer, "POST /v1/reports/publications/:id/publish").await;
    let (s, _) = send(&h.app, "POST", &path, &viewer, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_second_approver_publishes_once_and_the_export_then_works() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (_, second) = session_for(&h, &[Role::Admin]).await;
    let t = tag();
    let units = [(format!("U{t}"), 9usize), (format!("V{t}"), 12usize)];
    let borrowed: Vec<(&str, usize)> = units.iter().map(|(u, n)| (u.as_str(), *n)).collect();
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &borrowed).await;
    let (_, created) = create_publication(&h, &admin, version, None).await;
    let id = created["id"].as_i64().unwrap();
    let path = format!("/v1/reports/publications/{id}/publish");

    step_up(&h, &second, "POST /v1/reports/publications/:id/publish").await;
    let (s, body) = send(&h.app, "POST", &path, &second, None).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["status"], json!("published"));
    assert!(body["published_by"].is_i64(), "the approver is recorded");
    // The live response is exactly the schema's type (components/schemas/PublicationSummary).
    let typed: nirapad_server::reports::publication_http::PublicationSummary =
        serde_json::from_value(body.clone()).expect("response matches PublicationSummary");
    assert_eq!(typed.status, "published");
    assert_ne!(
        body["published_by"], body["created_by"],
        "approver differs from creator"
    );

    // A second publish of the same publication is refused.
    let (_, third) = session_for(&h, &[Role::Admin]).await;
    step_up(&h, &third, "POST /v1/reports/publications/:id/publish").await;
    let (s, _) = send(&h.app, "POST", &path, &third, None).await;
    assert_eq!(s, StatusCode::CONFLICT);

    let (s, _, _) = raw_get(&h, &format!("/v1/reports/publications/{id}/xlsx"), &admin).await;
    assert_eq!(s, StatusCode::OK, "a published publication exports");
}

#[tokio::test]
async fn the_database_refuses_a_creator_publish_even_without_the_route() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (creator, admin) = session_for(&h, &[Role::Admin]).await;
    let t = tag();
    let units = [(format!("W{t}"), 9usize)];
    let borrowed: Vec<(&str, usize)> = units.iter().map(|(u, n)| (u.as_str(), *n)).collect();
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &borrowed).await;
    let (_, created) = create_publication(&h, &admin, version, None).await;
    let id = created["id"].as_i64().unwrap();

    let owner_db = owner();
    let c = owner_db.get().await.unwrap();
    let err = c
        .execute(
            "INSERT INTO report_publication_events (publication_id, status, actor_id)
             VALUES ($1, 'published', $2)",
            &[&id, &creator],
        )
        .await
        .expect_err("creator publish must be refused by the trigger");
    assert!(
        err.to_string().contains("two-person rule"),
        "refused by the two-person trigger: {err}"
    );
}

#[tokio::test]
async fn publication_status_events_are_append_only_for_the_runtime_role() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let t = tag();
    let units = [(format!("X{t}"), 9usize)];
    let borrowed: Vec<(&str, usize)> = units.iter().map(|(u, n)| (u.as_str(), *n)).collect();
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &borrowed).await;
    let (_, created) = create_publication(&h, &admin, version, None).await;
    let id = created["id"].as_i64().unwrap();

    let app_db = db::pool(&env("TEST_DATABASE_URL"), 2).unwrap();
    let c = app_db.get().await.unwrap();
    assert!(c
        .execute(
            "UPDATE report_publication_events SET status = 'draft' WHERE publication_id = $1",
            &[&id],
        )
        .await
        .is_err());
    assert!(c
        .execute(
            "DELETE FROM report_publication_events WHERE publication_id = $1",
            &[&id]
        )
        .await
        .is_err());
}

/// GET with the given bearer token, returning status, headers and body bytes.
async fn raw_get(h: &Harness, uri: &str, token: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut req = Request::builder()
        .method("GET")
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(fresh_addr()));
    let resp = h.app.clone().oneshot(req).await.expect("infallible");
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = hyper::body::to_bytes(resp.into_body()).await.unwrap();
    (status, headers, bytes.to_vec())
}
