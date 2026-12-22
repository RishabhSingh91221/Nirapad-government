//! Route-level checks through the full router and gate, on PostgreSQL.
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

async fn unit(h: &Harness) -> i64 {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let c = h.state.auth.db.get().await.unwrap();
    c.query_one(
        "INSERT INTO geo_units (code, name_en, level) VALUES ($1, 'Test unit', 'district') RETURNING id",
        &[&format!("RT{}{}", std::process::id(), n)],
    )
    .await
    .unwrap()
    .get(0)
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

#[tokio::test]
async fn sync_replay_over_http_returns_conflict_and_stores_once() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::FieldOfficer]).await;
    let unit_id = unit(&h).await;
    let uuid = format!("http-dev-{}", COUNTER.fetch_add(1, Ordering::SeqCst));

    let (s, _) = send(
        &h.app,
        "POST",
        "/v1/mobile/devices",
        &token,
        Some(json!({"device_uuid": uuid, "platform": "android", "app_version": "1.0.0"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let batch = json!({"device_uuid": uuid, "observations": [
        {"client_id": "a1", "unit_id": unit_id, "observed_at": NOW, "payload": {"depth_cm": 30}},
        {"client_id": "a2", "unit_id": unit_id, "observed_at": NOW, "payload": {"depth_cm": 31}}
    ]});
    let (s, first) = send(
        &h.app,
        "POST",
        "/v1/sync/observations",
        &token,
        Some(batch.clone()),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(first["accepted"], json!(2));

    // Replay of the same batch: 409 Conflict, every item reported as a duplicate.
    let (s, replay) = send(&h.app, "POST", "/v1/sync/observations", &token, Some(batch)).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(replay["duplicates"], json!(2));
    assert_eq!(replay["accepted"], json!(0));
}

#[tokio::test]
async fn citizen_cannot_submit_or_read_as_another_user() {
    let h = setup().await;
    let (me, token) = session_for(&h, &[Role::Citizen]).await;
    let (other, other_token) = session_for(&h, &[Role::Citizen]).await;
    let unit_id = unit(&h).await;

    // The body names another user; it must be ignored and the session's account used.
    let (s, rec) = send(&h.app, "POST", "/v1/recommendations", &token, Some(json!({
        "user_id": other, "unit_id": unit_id, "category": "flood", "body": "water on road", "day": 20000
    }))).await;
    assert_eq!(s, StatusCode::OK, "{rec}");

    // Reading with a query string naming another user returns only the session's own items.
    let (s, mine) = send(
        &h.app,
        "GET",
        &format!("/v1/recommendations/mine?user_id={other}"),
        &token,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let list = mine.as_array().expect("list");
    assert!(list.iter().any(|r| r["body"] == "water on road"));
    let (_, theirs) = send(
        &h.app,
        "GET",
        "/v1/recommendations/mine",
        &other_token,
        None,
    )
    .await;
    assert!(
        theirs
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["body"] != "water on road"),
        "the named user must not see the submission"
    );
    let _ = me;
}

#[tokio::test]
async fn publisher_identity_comes_from_session_not_body() {
    let h = setup().await;
    let (steward_a, token_a) = session_for(&h, &[Role::DataSteward]).await;
    let (steward_b, token_b) = session_for(&h, &[Role::DataSteward]).await;
    let (_, field_token) = session_for(&h, &[Role::FieldOfficer]).await;
    let (_, registrar) = session_for(&h, &[Role::DomainAdmin]).await;
    let (_, reviewer) = session_for(&h, &[Role::DomainAdmin]).await;
    let _ = steward_b;
    let (source_status, source) = send(
        &h.app,
        "POST",
        "/v1/sources",
        &registrar,
        Some(json!({
            "code": format!("route_source_{}", std::process::id()),
            "kind": "file_drop",
            "stale_after_secs": 3600
        })),
    )
    .await;
    assert_eq!(source_status, StatusCode::OK, "{source}");
    let source_id = source["id"].as_i64().unwrap();
    step_up(&h, &reviewer, "POST /v1/sources/:id/license").await;
    let (review_status, review) = send(
        &h.app,
        "POST",
        &format!("/v1/sources/{source_id}/license"),
        &reviewer,
        Some(json!({
            "dataset_code": "water_level_readings",
            "license_ref": "LIC-TEST",
            "evidence_ref": "https://evidence.test/route-flow",
            "status": "approved"
        })),
    )
    .await;
    assert_eq!(review_status, StatusCode::OK, "{review}");
    // Content is unique per run: the upload checksum must be unique.
    let csv = format!(
        "unit_code,level_m,observed_on\nU{}-{},1.5,2024-06-01\n",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    );
    let content = STANDARD.encode(&csv);
    let upload = |t: &str| {
        let content = content.clone();
        let t = t.to_string();
        let app = h.app.clone();
        async move {
            send(
                &app,
                "POST",
                "/v1/uploads",
                &t,
                Some(json!({
                    "filename": format!("w{}.csv", COUNTER.fetch_add(1, Ordering::SeqCst)),
                    "content_base64": content, "classification": "internal",
                    "source_id": source_id
                })),
            )
            .await
        }
    };
    let (s, up) = upload(&token_a).await;
    assert_eq!(s, StatusCode::OK, "{up}");
    let up_id = up["id"].as_i64().unwrap();

    // A field officer cannot publish at all.
    step_up(&h, &field_token, "POST /v1/uploads/:id/publish").await;
    let (s, _) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{up_id}/publish"),
        &field_token,
        Some(json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // The uploader cannot publish their own upload, even if the body claims otherwise.
    step_up(&h, &token_a, "POST /v1/uploads/:id/publish").await;
    let (s, _) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{up_id}/publish"),
        &token_a,
        Some(json!({
            "publisher_id": steward_b, "is_data_steward": true
        })),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Another steward publishes; the body's publisher id is irrelevant.
    step_up(&h, &token_b, "POST /v1/uploads/:id/review").await;
    let (review_status, review) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{up_id}/review"),
        &token_b,
        Some(json!({
            "decision": "approved",
            "reason": "verified route-flow fixture"
        })),
    )
    .await;
    assert_eq!(review_status, StatusCode::OK, "{review}");
    step_up(&h, &token_b, "POST /v1/uploads/:id/publish").await;
    let (s, published) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{up_id}/publish"),
        &token_b,
        Some(json!({
            "publisher_id": steward_a
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{published}");
    assert_eq!(published["status"], json!("published"));

    // Publishing again is a conflict: the transition happens once.
    step_up(&h, &token_b, "POST /v1/uploads/:id/publish").await;
    let (s, _) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{up_id}/publish"),
        &token_b,
        Some(json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn hazard_unit_state_route_is_served() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::Viewer]).await;
    let unit_id = unit(&h).await;
    let (s, body) = send(
        &h.app,
        "GET",
        &format!("/v1/hazard/units/{unit_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["unit_id"], json!(unit_id));
    assert!(
        body["state"].is_null(),
        "a unit with no evaluations has no state yet"
    );
    assert_eq!(body["shadow"]["dispatch"], json!(false));
}
