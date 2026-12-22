//! Passkey recovery checks through the full router and gate, on PostgreSQL.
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
use nirapad_server::recovery;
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

/// An account with a known email and password, and a live MFA-verified session for it.
async fn account_with_session(h: &Harness, roles: &[Role]) -> (i64, String, String) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let email = format!("recover{}{}@test.in", std::process::id(), n);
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
    (id, email, token)
}

async fn add_passkey(h: &Harness, account: i64) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let c = h.state.auth.db.get().await.unwrap();
    c.execute(
        "INSERT INTO passkeys (user_id, credential_id, public_key) VALUES ($1, $2, $3)",
        &[
            &account,
            &format!("cred-{}-{n}", std::process::id()),
            &vec![1u8, 2, 3],
        ],
    )
    .await
    .unwrap();
}

async fn issue_token_for(h: &Harness, admin: &str, target: i64) -> String {
    step_up(h, admin, "POST /v1/auth/recovery/issue").await;
    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/auth/recovery/issue",
        admin,
        Some(json!({ "account_id": target })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    body["recovery_token"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn redemption_revokes_passkeys_and_sessions_and_is_single_use() {
    let h = setup().await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (target, email, target_session) = account_with_session(&h, &[Role::DataSteward]).await;
    add_passkey(&h, target).await;
    let token = issue_token_for(&h, &admin, target).await;

    // Wrong password: refused, and the token is not spent.
    let (s, _) = send(
        &h.app,
        "POST",
        "/v1/auth/recovery/redeem",
        "",
        Some(json!({"username": email, "password": "wrong password", "token": token})),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/auth/recovery/redeem",
        "",
        Some(
            json!({"username": email, "password": "correct horse battery staple", "token": token}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");

    let c = h.state.auth.db.get().await.unwrap();
    let live_passkeys: i64 = c
        .query_one(
            "SELECT COUNT(*) FROM passkeys WHERE user_id = $1 AND revoked_at IS NULL",
            &[&target],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(live_passkeys, 0);

    // The old session no longer works.
    let (s, _) = send(&h.app, "GET", "/v1/auth/me", &target_session, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // The same token cannot be used twice.
    let (s, _) = send(
        &h.app,
        "POST",
        "/v1/auth/recovery/redeem",
        "",
        Some(
            json!({"username": email, "password": "correct horse battery staple", "token": token}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn administrator_cannot_issue_recovery_for_themselves() {
    let h = setup().await;
    let (admin_id, admin) = session_for(&h, &[Role::Admin]).await;
    step_up(&h, &admin, "POST /v1/auth/recovery/issue").await;
    let (s, _) = send(
        &h.app,
        "POST",
        "/v1/auth/recovery/issue",
        &admin,
        Some(json!({ "account_id": admin_id })),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn issuing_needs_a_fresh_passkey_step_up() {
    let h = setup().await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (target, _, _) = account_with_session(&h, &[Role::DataSteward]).await;
    let (s, _) = send(
        &h.app,
        "POST",
        "/v1/auth/recovery/issue",
        &admin,
        Some(json!({ "account_id": target })),
    )
    .await;
    assert_ne!(s, StatusCode::OK);
}

#[tokio::test]
async fn expired_token_is_refused() {
    let h = setup().await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (target, email, _) = account_with_session(&h, &[Role::DataSteward]).await;
    let token = issue_token_for(&h, &admin, target).await;
    let c = h.state.auth.db.get().await.unwrap();
    c.execute(
        "UPDATE passkey_recoveries SET issued_at = $2, expires_at = $3 WHERE account_id = $1",
        &[&target, &(NOW - 2 * recovery::TTL_SECS), &(NOW - 1)],
    )
    .await
    .unwrap();
    let (s, _) = send(
        &h.app,
        "POST",
        "/v1/auth/recovery/redeem",
        "",
        Some(
            json!({"username": email, "password": "correct horse battery staple", "token": token}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}
