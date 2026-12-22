//! Break-glass checks through the full router and gate, on PostgreSQL.
//! Identity comes from the session: body fields that name an actor are ignored.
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
    format!("10.{}.{}.{}:4000", (n >> 16) & 255, (n >> 8) & 255, n & 255)
        .parse()
        .unwrap()
}

/// A live, MFA-verified session with the given roles. Returns (account id, bearer token).
async fn session_for(h: &Harness, roles: &[Role]) -> (i64, String) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let email = format!("route{}{}@test.in", std::process::id(), n);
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

/// Records a fresh step-up bound to one route for this session (test shortcut; the real path is
/// a passkey ceremony, covered in passkey_flow.rs). A step-up is consumed by one use.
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

/// Makes a request, has a second administrator approve it with a step-up, and returns the id.
async fn grant(h: &Harness, requester_token: &str, admin_token: &str) -> i64 {
    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/break-glass",
        requester_token,
        Some(json!({"reason": "production database unreachable"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let id = body["request_id"].as_i64().unwrap();
    let path = format!("/v1/break-glass/{id}/approve");
    step_up(h, admin_token, "POST /v1/break-glass/:id/approve").await;
    let (s, body) = send(&h.app, "POST", &path, admin_token, None).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    id
}

#[tokio::test]
async fn super_admin_has_no_standing_access() {
    let h = setup().await;
    let (_, sa) = session_for(&h, &[Role::SuperAdmin]).await;
    let (s, _) = send(&h.app, "GET", "/v1/drift/checks/prod", &sa, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn request_then_second_admin_approval_grants_recorded_access() {
    let h = setup().await;
    let (sa_id, sa) = session_for(&h, &[Role::SuperAdmin]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/break-glass",
        &sa,
        Some(json!({"reason": "production database unreachable"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    // A request alone grants nothing.
    let (s, _) = send(&h.app, "GET", "/v1/drift/checks/prod", &sa, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // Approval without a fresh step-up is refused.
    let id = body["request_id"].as_i64().unwrap();
    let (s, _) = send(
        &h.app,
        "POST",
        &format!("/v1/break-glass/{id}/approve"),
        &admin,
        None,
    )
    .await;
    assert_ne!(s, StatusCode::OK);
    step_up(&h, &admin, "POST /v1/break-glass/:id/approve").await;
    let (s, body) = send(
        &h.app,
        "POST",
        &format!("/v1/break-glass/{id}/approve"),
        &admin,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    // The super-administrator now reaches an administrator route.
    let (s, _) = send(&h.app, "GET", "/v1/drift/checks/prod", &sa, None).await;
    assert_eq!(s, StatusCode::OK);
    // And the use is recorded against the grant.
    let c = h.state.auth.db.get().await.unwrap();
    let uses: i64 = c
        .query_one(
            "SELECT COUNT(*) FROM break_glass_uses WHERE account_id = $1",
            &[&sa_id],
        )
        .await
        .unwrap()
        .get(0);
    assert!(uses >= 1, "use of the grant must be recorded");
}

#[tokio::test]
async fn requester_cannot_approve_own_request() {
    let h = setup().await;
    let (_, sa) = session_for(&h, &[Role::SuperAdmin, Role::Admin]).await;
    let (_, body) = send(
        &h.app,
        "POST",
        "/v1/break-glass",
        &sa,
        Some(json!({"reason": "production database unreachable"})),
    )
    .await;
    let id = body["request_id"].as_i64().unwrap();
    step_up(&h, &sa, "POST /v1/break-glass/:id/approve").await;
    let (s, _) = send(
        &h.app,
        "POST",
        &format!("/v1/break-glass/{id}/approve"),
        &sa,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn elevated_account_cannot_approve_others() {
    let h = setup().await;
    let (_, sa) = session_for(&h, &[Role::SuperAdmin]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    grant(&h, &sa, &admin).await;
    let (_, sa2) = session_for(&h, &[Role::SuperAdmin]).await;
    let (_, body) = send(
        &h.app,
        "POST",
        "/v1/break-glass",
        &sa2,
        Some(json!({"reason": "production database unreachable"})),
    )
    .await;
    let id = body["request_id"].as_i64().unwrap();
    step_up(&h, &sa, "POST /v1/break-glass/:id/approve").await;
    let (s, _) = send(
        &h.app,
        "POST",
        &format!("/v1/break-glass/{id}/approve"),
        &sa,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn grant_ends_after_its_window() {
    let h = setup().await;
    let (sa_id, sa) = session_for(&h, &[Role::SuperAdmin]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let id = grant(&h, &sa, &admin).await;
    let (s, _) = send(&h.app, "GET", "/v1/drift/checks/prod", &sa, None).await;
    assert_eq!(s, StatusCode::OK);
    let c = h.state.auth.db.get().await.unwrap();
    c.execute(
        "UPDATE break_glass_requests SET active_until = $2 WHERE id = $1",
        &[&id, &(NOW - 1)],
    )
    .await
    .unwrap();
    let (s, _) = send(&h.app, "GET", "/v1/drift/checks/prod", &sa, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let _ = sa_id;
}

#[tokio::test]
async fn approval_window_closes() {
    let h = setup().await;
    let (_, sa) = session_for(&h, &[Role::SuperAdmin]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (_, body) = send(
        &h.app,
        "POST",
        "/v1/break-glass",
        &sa,
        Some(json!({"reason": "production database unreachable"})),
    )
    .await;
    let id = body["request_id"].as_i64().unwrap();
    let c = h.state.auth.db.get().await.unwrap();
    c.execute(
        "UPDATE break_glass_requests SET requested_at = $2 WHERE id = $1",
        &[&id, &(NOW - 10_000)],
    )
    .await
    .unwrap();
    step_up(&h, &admin, "POST /v1/break-glass/:id/approve").await;
    let (s, _) = send(
        &h.app,
        "POST",
        &format!("/v1/break-glass/{id}/approve"),
        &admin,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn short_reason_is_refused() {
    let h = setup().await;
    let (_, sa) = session_for(&h, &[Role::SuperAdmin]).await;
    let (s, _) = send(
        &h.app,
        "POST",
        "/v1/break-glass",
        &sa,
        Some(json!({"reason": "why"})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}
