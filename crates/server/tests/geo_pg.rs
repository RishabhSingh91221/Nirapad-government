//! Geography and alerts persisted in PostgreSQL, through the HTTP API.
//! Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
    Router,
};
use nirapad_server::app::{build_router_with_state, AppState};
use nirapad_server::authz::Role;
use nirapad_server::clock::FixedClock;
use nirapad_server::db;
use nirapad_server::identity::accounts;
use nirapad_server::identity::session::issue_token;
use nirapad_server::identity::sessions;
use nirapad_server::identity::DEFAULT_TTL_SECS;
use serde_json::{json, Value};
use tower::ServiceExt;

const NOW: i64 = 1_800_000_000;
const PASS: &str = "correct horse battery staple";
static COUNTER: AtomicU32 = AtomicU32::new(0);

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
    let pool = db::pool(&env("TEST_DATABASE_URL"), 4).expect("pool");
    let state = AppState::with_options(
        pool,
        Arc::new(FixedClock::new(NOW)),
        DEFAULT_TTL_SECS,
        vec!["127.0.0.1".into()],
        None,
    );
    Harness {
        app: build_router_with_state(state.clone()),
        state,
    }
}

fn fresh_addr() -> SocketAddr {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst) + 1;
    format!("10.{}.{}.{}:4200", (n >> 16) & 255, (n >> 8) & 255, n & 255)
        .parse()
        .unwrap()
}

/// A live session for a fresh account. `action` pre-records a step-up for that route.
async fn session_with_step_up(h: &Harness, roles: &[Role], action: Option<&str>) -> (i64, String) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let email = format!("geo{}{}@test.in", std::process::id(), n);
    let id = accounts::create(&h.state.auth.db, &email, PASS, roles)
        .await
        .unwrap();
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
    if let Some(a) = action {
        sessions::mark_step_up(&h.state.auth.db, id_of_session(h, &th).await, NOW, a)
            .await
            .unwrap();
    }
    (id, token)
}

async fn id_of_session(h: &Harness, token_hash: &str) -> i64 {
    let c = h.state.auth.db.get().await.unwrap();
    c.query_one(
        "SELECT id FROM sessions WHERE token_hash = $1",
        &[&token_hash],
    )
    .await
    .unwrap()
    .get(0)
}

fn req(method: &str, uri: &str, token: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn send(app: &Router, mut r: Request<Body>) -> (StatusCode, Value) {
    r.extensions_mut().insert(ConnectInfo(fresh_addr()));
    let resp = app.clone().oneshot(r).await.expect("infallible service");
    let status = resp.status();
    let bytes = hyper::body::to_bytes(resp.into_body()).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn unique_code(tag: &str) -> String {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("{tag}{}{}", std::process::id(), n)
}

#[tokio::test]
async fn unit_is_persisted_and_readable_through_the_api() {
    let h = setup().await;
    let code = unique_code("STATE");
    let (_, token) =
        session_with_step_up(&h, &[Role::DataSteward], Some("POST /v1/geo/units")).await;

    let (s, created) = send(
        &h.app,
        req(
            "POST",
            "/v1/geo/units",
            &token,
            json!({"code": code, "name_en": "Bihar", "level": "state"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "create: {created}");
    let id = created["id"].as_i64().unwrap();

    // The row is in PostgreSQL, not only in memory.
    let c = h.state.auth.db.get().await.unwrap();
    let row = c
        .query_one("SELECT name_en, level FROM geo_units WHERE id = $1", &[&id])
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "Bihar");
    assert_eq!(row.get::<_, String>(1), "state");
    drop(c);
}

#[tokio::test]
async fn duplicate_code_and_missing_parent_are_refused() {
    let h = setup().await;
    let code = unique_code("DIST");
    let (_, token) =
        session_with_step_up(&h, &[Role::DataSteward], Some("POST /v1/geo/units")).await;
    let (s, _) = send(
        &h.app,
        req(
            "POST",
            "/v1/geo/units",
            &token,
            json!({"code": code, "name_en": "A", "level": "district"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let (_, token) =
        session_with_step_up(&h, &[Role::DataSteward], Some("POST /v1/geo/units")).await;
    let (s, _) = send(
        &h.app,
        req(
            "POST",
            "/v1/geo/units",
            &token,
            json!({"code": code, "name_en": "B", "level": "district"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "duplicate code");

    let (_, token) =
        session_with_step_up(&h, &[Role::DataSteward], Some("POST /v1/geo/units")).await;
    let (s, _) = send(
        &h.app,
        req("POST", "/v1/geo/units", &token, json!({"code": unique_code("BLK"), "name_en": "C", "level": "block", "parent_id": 999_999_999})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "missing parent");
}

#[tokio::test]
async fn alert_on_a_persisted_unit_is_stored_and_missing_unit_is_not_found() {
    let h = setup().await;
    let c = h.state.auth.db.get().await.unwrap();
    let unit_id: i64 = c
        .query_one(
            "INSERT INTO geo_units (code, name_en, level) VALUES ($1, 'Ghat', 'village') RETURNING id",
            &[&unique_code("VIL")],
        )
        .await
        .unwrap()
        .get(0);
    drop(c);

    let (_, token) = session_with_step_up(&h, &[Role::AlertApprover], None).await;
    let (s, alert) = send(
        &h.app,
        req(
            "POST",
            "/v1/alerts",
            &token,
            json!({"unit_id": unit_id, "level": "WATCH"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "create alert: {alert}");
    let alert_id = alert["id"].as_i64().unwrap();

    let c = h.state.auth.db.get().await.unwrap();
    let state: String = c
        .query_one("SELECT state FROM alert_drafts WHERE id = $1", &[&alert_id])
        .await
        .unwrap()
        .get(0);
    assert_eq!(state, "pending_approval");
    drop(c);

    let (s, _) = send(
        &h.app,
        req(
            "POST",
            "/v1/alerts",
            &token,
            json!({"unit_id": 999_999_999, "level": "WATCH"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "unknown unit");
}
