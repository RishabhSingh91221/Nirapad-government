//! Reply 4 carry-over: HTTP role, step-up and happy-path tests for the change engine
//! (/v1/changes/*) and the kill switch (/v1/killswitch*), through the full router and route gate.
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
    format!("10.{}.{}.{}:4100", (n >> 16) & 255, (n >> 8) & 255, n & 255)
        .parse()
        .unwrap()
}

/// A live, MFA-verified session with the given roles. Returns (account id, bearer token).
async fn session_for(h: &Harness, roles: &[Role]) -> (i64, String) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let email = format!("gov{}{}@test.in", std::process::id(), n);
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

/// Records a fresh step-up bound to one route pattern for this session. The real path is a passkey
/// ceremony (passkey_flow.rs); this shortcut sets the same columns. A step-up is consumed by one use.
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

/// Proposes a low-risk change as a model steward and returns its id.
async fn propose_change(h: &Harness, token: &str) -> i64 {
    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/changes",
        token,
        Some(json!({"risk": "low", "window_days": 7})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    body["id"].as_i64().expect("change id")
}

// ---- change engine: roles -------------------------------------------------------------------

#[tokio::test]
async fn change_routes_refuse_roles_without_access() {
    let h = setup().await;
    let (_, steward) = session_for(&h, &[Role::ModelSteward]).await;
    let id = propose_change(&h, &steward).await;
    let (_, viewer) = session_for(&h, &[Role::Viewer]).await;
    let (_, citizen) = session_for(&h, &[Role::Citizen]).await;
    let (_, field) = session_for(&h, &[Role::FieldOfficer]).await;

    // Proposing: only model steward, domain admin and admin. Field officers and viewers are refused.
    for t in [&viewer, &citizen, &field] {
        let (s, _) = send(
            &h.app,
            "POST",
            "/v1/changes",
            t,
            Some(json!({"risk": "low"})),
        )
        .await;
        assert_eq!(
            s,
            StatusCode::FORBIDDEN,
            "propose must be refused for this role"
        );
    }

    // Reading a change: a viewer has no read permission on this route.
    let (s, _) = send(&h.app, "GET", &format!("/v1/changes/{id}"), &viewer, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Acting on a change: a model steward may propose but may not approve, even with a step-up.
    step_up(&h, &steward, "POST /v1/changes/:id/approve").await;
    let (s, _) = send(
        &h.app,
        "POST",
        &format!("/v1/changes/{id}/approve"),
        &steward,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

// ---- change engine: step-up -----------------------------------------------------------------

#[tokio::test]
async fn change_approval_requires_a_fresh_step_up_bound_to_that_route() {
    let h = setup().await;
    let (_, steward) = session_for(&h, &[Role::ModelSteward]).await;
    let id = propose_change(&h, &steward).await;
    let (_, approver) = session_for(&h, &[Role::DomainAdmin]).await;
    let approve_uri = format!("/v1/changes/{id}/approve");

    // No step-up at all: refused with the step-up code, and the change is not approved.
    let (s, body) = send(&h.app, "POST", &approve_uri, &approver, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], json!("step_up_required"));

    // A step-up issued for a different route does not count.
    step_up(&h, &approver, "POST /v1/changes/:id/reject").await;
    let (s, body) = send(&h.app, "POST", &approve_uri, &approver, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], json!("step_up_required"));

    // The right step-up is accepted once: the approval succeeds.
    step_up(&h, &approver, "POST /v1/changes/:id/approve").await;
    let (s, body) = send(&h.app, "POST", &approve_uri, &approver, None).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["change"]["state"], json!("approved"));

    // The step-up was consumed: a second approval without a new step-up is refused.
    let (s, body) = send(&h.app, "POST", &approve_uri, &approver, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], json!("step_up_required"));
}

// ---- change engine: permitted happy path ----------------------------------------------------

#[tokio::test]
async fn change_happy_path_runs_from_proposal_to_verified() {
    let h = setup().await;
    let (_, steward) = session_for(&h, &[Role::ModelSteward]).await;
    let id = propose_change(&h, &steward).await;
    let (_, approver) = session_for(&h, &[Role::DomainAdmin]).await;

    step_up(&h, &approver, "POST /v1/changes/:id/approve").await;
    let (s, body) = send(
        &h.app,
        "POST",
        &format!("/v1/changes/{id}/approve"),
        &approver,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");

    step_up(&h, &approver, "POST /v1/changes/:id/schedule").await;
    let (s, body) = send(
        &h.app,
        "POST",
        &format!("/v1/changes/{id}/schedule"),
        &approver,
        // Apply is refused before the scheduled time; the fixed clock is already at NOW.
        Some(json!({"at": NOW})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["change"]["state"], json!("scheduled"));

    step_up(&h, &approver, "POST /v1/changes/:id/apply").await;
    let (s, body) = send(
        &h.app,
        "POST",
        &format!("/v1/changes/{id}/apply"),
        &approver,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["change"]["state"], json!("applied"));

    // Verify needs no step-up; a passing verification closes the change.
    let (s, body) = send(
        &h.app,
        "POST",
        &format!("/v1/changes/{id}/verify"),
        &approver,
        Some(json!({"ok": true})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["change"]["state"], json!("verified"));

    // The history records each transition, and the read route returns it.
    let (s, read) = send(&h.app, "GET", &format!("/v1/changes/{id}"), &steward, None).await;
    assert_eq!(s, StatusCode::OK, "{read}");
    let history = read["change"]["history"].as_array().expect("history");
    assert!(history.len() >= 4, "every transition is recorded: {read}");
}

// ---- kill switch: roles ---------------------------------------------------------------------

#[tokio::test]
async fn killswitch_routes_refuse_roles_without_access() {
    let h = setup().await;
    let (_, steward) = session_for(&h, &[Role::DataSteward]).await;
    let (_, viewer) = session_for(&h, &[Role::Viewer]).await;
    let (_, auditor) = session_for(&h, &[Role::Auditor]).await;

    // Engaging a stop is admin only. A data steward is refused even with a step-up.
    step_up(&h, &steward, "POST /v1/killswitch").await;
    let (s, _) = send(
        &h.app,
        "POST",
        "/v1/killswitch",
        &steward,
        Some(json!({"scope": "component", "component": "uploads", "reason": "test"})),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Listing is open to auditors and data stewards, not to viewers.
    let (s, _) = send(&h.app, "GET", "/v1/killswitch", &viewer, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, body) = send(&h.app, "GET", "/v1/killswitch", &auditor, None).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(body["stops"].is_array());
}

// ---- kill switch: step-up and happy path ----------------------------------------------------

#[tokio::test]
async fn killswitch_engage_and_lift_need_step_up_and_a_different_admin() {
    let h = setup().await;
    let (_, admin_a) = session_for(&h, &[Role::Admin]).await;
    let (_, admin_b) = session_for(&h, &[Role::Admin]).await;
    let engage = json!({"scope": "component", "component": "uploads-http-test", "reason": "drill"});

    // Without step-up the engage is refused with the step-up code and nothing is recorded.
    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/killswitch",
        &admin_a,
        Some(engage.clone()),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], json!("step_up_required"));

    // With the right step-up the engage succeeds and returns the stop id.
    step_up(&h, &admin_a, "POST /v1/killswitch").await;
    let (s, body) = send(&h.app, "POST", "/v1/killswitch", &admin_a, Some(engage)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let stop_id = body["id"].as_i64().expect("stop id");

    // The engaging admin may not lift their own stop, even with a step-up.
    step_up(&h, &admin_a, "POST /v1/killswitch/:id/lift").await;
    let (s, _) = send(
        &h.app,
        "POST",
        &format!("/v1/killswitch/{stop_id}/lift"),
        &admin_a,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "self-lift must be refused");

    // A different admin lifts it with a fresh step-up bound to the lift route.
    step_up(&h, &admin_b, "POST /v1/killswitch/:id/lift").await;
    let (s, body) = send(
        &h.app,
        "POST",
        &format!("/v1/killswitch/{stop_id}/lift"),
        &admin_b,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["lifted"], json!(true));

    // The stop is listed, not removed: it now shows as lifted, not active.
    let (s, list) = send(&h.app, "GET", "/v1/killswitch", &admin_a, None).await;
    assert_eq!(s, StatusCode::OK);
    let mine = list["stops"]
        .as_array()
        .unwrap()
        .iter()
        .find(|st| st["id"] == json!(stop_id))
        .expect("stop still listed");
    assert_eq!(mine["active"], json!(false));
}
