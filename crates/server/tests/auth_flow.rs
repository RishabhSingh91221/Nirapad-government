//! Identity gate against a real PostgreSQL database, connecting as the runtime role.
//! Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).
//! Each test uses unique accounts and client addresses, so tests can run in parallel.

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
use nirapad_server::authz::{Role, RoutePolicy};
use nirapad_server::clock::FixedClock;
use nirapad_server::db;
use nirapad_server::identity::accounts;
use nirapad_server::identity::session::{hash_token, issue_token};
use nirapad_server::identity::sessions;
use nirapad_server::identity::totp::{self, TotpKey};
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
    clock: FixedClock,
}

async fn setup() -> Harness {
    db::migrate(&env("TEST_MIGRATION_URL"))
        .await
        .expect("migrations");
    let pool = db::pool(&env("TEST_DATABASE_URL"), 4).expect("pool");
    let key = TotpKey::from_base64(&STANDARD.encode([9u8; 32])).unwrap();
    let clock = FixedClock::new(NOW);
    let state = AppState::with_options(
        pool,
        Arc::new(clock.clone()),
        DEFAULT_TTL_SECS,
        vec!["127.0.0.1".into()],
        Some(key),
    );
    Harness {
        app: build_router_with_state(state.clone()),
        state,
        clock,
    }
}

/// A unique address per call so rate limits never collide across tests.
fn fresh_addr() -> SocketAddr {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst) + 1;
    format!("10.{}.{}.{}:4000", (n >> 16) & 255, (n >> 8) & 255, n & 255)
        .parse()
        .unwrap()
}

fn unique_email(tag: &str) -> String {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("{tag}{}{}@test.in", std::process::id(), n)
}

/// A real geography unit, so alerts satisfy their foreign key.
async fn make_unit(h: &Harness) -> i64 {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let code = format!("TST{}{}", std::process::id(), n);
    let c = h.state.auth.db.get().await.unwrap();
    c.query_one(
        "INSERT INTO geo_units (code, name_en, level) VALUES ($1, 'Test unit', 'district') RETURNING id",
        &[&code],
    )
    .await
    .unwrap()
    .get(0)
}

async fn make_account(h: &Harness, tag: &str, roles: &[Role]) -> (i64, String) {
    let email = unique_email(tag);
    let id = accounts::create(&h.state.auth.db, &email, PASS, roles)
        .await
        .expect("account");
    (id, email)
}

/// Injects a live session directly (test-only shortcut for bearer-token tests).
async fn session_for(h: &Harness, roles: &[Role], mfa_verified: bool) -> (i64, String) {
    let (id, _) = make_account(h, "sess", roles).await;
    let (token, th) = issue_token();
    let (csrf, _) = issue_token();
    sessions::create(
        &h.state.auth.db,
        id,
        &th,
        &csrf,
        mfa_verified,
        NOW,
        DEFAULT_TTL_SECS,
        "test",
    )
    .await
    .unwrap();
    (id, token)
}

/// Records a fresh step-up bound to one route, for the session behind this token (test shortcut;
/// the real path is a passkey ceremony, covered in passkey_flow.rs).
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

async fn send(app: &Router, mut req: Request<Body>) -> (StatusCode, Value, Option<String>) {
    req.extensions_mut().insert(ConnectInfo(fresh_addr()));
    let resp = app.clone().oneshot(req).await.expect("infallible service");
    let status = resp.status();
    let set_cookie = resp
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = hyper::body::to_bytes(resp.into_body()).await.unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body, set_cookie)
}

fn json_req(method: &str, uri: &str, headers: &[(&str, String)], body: Value) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    for (k, v) in headers {
        b = b.header(*k, v);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

fn get(uri: &str, headers: &[(&str, String)]) -> Request<Body> {
    let mut b = Request::builder().method("GET").uri(uri);
    for (k, v) in headers {
        b = b.header(*k, v);
    }
    b.body(Body::empty()).unwrap()
}

fn bearer(token: &str) -> Vec<(&'static str, String)> {
    vec![("authorization", format!("Bearer {token}"))]
}

fn cookie_pair(set_cookie: &str) -> String {
    set_cookie.split(';').next().unwrap().to_string()
}

#[test]
fn every_served_route_has_a_policy_entry() {
    let served = [
        ("GET", "/health/live"),
        ("GET", "/health/ready"),
        ("POST", "/v1/auth/login"),
        ("GET", "/v1/auth/me"),
        ("POST", "/v1/auth/logout"),
        ("POST", "/v1/auth/mfa"),
        ("POST", "/v1/auth/totp/enrol"),
        ("POST", "/v1/auth/totp/confirm"),
        ("GET", "/v1/subsystems"),
        ("POST", "/v1/subsystems/varsha/ingest"),
        ("POST", "/v1/subsystems/bhuskhalan/static"),
        ("POST", "/v1/subsystems/bhuskhalan/evaluate"),
        ("POST", "/v1/subsystems/gamya/facilities"),
        ("POST", "/v1/subsystems/gamya/gap"),
        ("POST", "/v1/subsystems/gram/profiles"),
        ("POST", "/v1/subsystems/bhumi/snapshots"),
        ("POST", "/v1/subsystems/bhumi/change"),
        ("POST", "/v1/subsystems/shahr/observations"),
        ("POST", "/v1/subsystems/jalvayu/projections"),
        ("POST", "/v1/subsystems/gunavatta/assess"),
        ("POST", "/v1/subsystems/pariksha/validate"),
        ("POST", "/v1/subsystems/prativedan/export"),
        ("POST", "/v1/geo/units"),
        ("GET", "/v1/geo/units/:id"),
        ("POST", "/v1/uploads"),
        ("POST", "/v1/uploads/:id/publish"),
        ("GET", "/v1/index/current"),
        ("POST", "/v1/index/weights"),
        ("POST", "/v1/index/weights/:version/approve"),
        ("POST", "/v1/index/compute"),
        ("POST", "/v1/hazard/thresholds"),
        ("POST", "/v1/hazard/thresholds/:id/approve"),
        ("POST", "/v1/hazard/units/:id/evaluate"),
        ("POST", "/v1/alerts"),
        ("GET", "/v1/alerts/:id"),
        ("POST", "/v1/alerts/:id/approve"),
        ("POST", "/v1/alerts/:id/reject"),
        ("POST", "/v1/audit/events"),
        ("POST", "/v1/audit/verify"),
        ("POST", "/v1/recommendations"),
        ("GET", "/v1/recommendations/mine"),
        ("POST", "/v1/recommendations/:id/decision"),
        ("POST", "/v1/maps/packages"),
        ("GET", "/v1/maps/packages/:id"),
        ("POST", "/v1/maps/packages/:id/publish"),
    ];
    for (m, p) in served {
        assert!(
            RoutePolicy::find(m, p).is_some(),
            "no policy entry for {m} {p}"
        );
    }
}

#[tokio::test]
async fn unauthenticated_protected_route_is_401() {
    let h = setup().await;
    let (status, body, _) = send(&h.app, get("/v1/index/current", &[])).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

#[tokio::test]
async fn unknown_route_is_refused_by_default_deny() {
    let h = setup().await;
    let (status, _, _) = send(&h.app, get("/v1/does-not-exist", &[])).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn viewer_login_sets_hardened_cookie_and_me_works() {
    let h = setup().await;
    let (_, email) = make_account(&h, "viewer", &[Role::Viewer]).await;
    let (status, body, cookie) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/login",
            &[],
            json!({"username": email, "password": PASS}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "signed_in");
    assert!(
        body.get("token").is_none(),
        "browser sign-in must not return the token"
    );
    let cookie = cookie.expect("set-cookie");
    for flag in ["HttpOnly", "Secure", "SameSite=Strict", "Path=/"] {
        assert!(cookie.contains(flag), "cookie missing {flag}");
    }
    let (status, me, _) = send(
        &h.app,
        get("/v1/auth/me", &[("cookie", cookie_pair(&cookie))]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["roles"], json!(["viewer"]));
    assert_eq!(me["mfa_verified"], true);
}

#[tokio::test]
async fn native_client_gets_token_in_body() {
    let h = setup().await;
    let (_, email) = make_account(&h, "field", &[Role::FieldOfficer]).await;
    let (status, body, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/login",
            &[("x-nirapad-client", "native".into())],
            json!({"username": email, "password": PASS}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let token = body["token"].as_str().expect("token").to_string();
    let (status, _, _) = send(&h.app, get("/v1/auth/me", &bearer(&token))).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn wrong_password_and_unknown_user_look_identical() {
    let h = setup().await;
    let (_, email) = make_account(&h, "viewer", &[Role::Viewer]).await;
    let (s1, b1, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/login",
            &[],
            json!({"username": email, "password": "wrong password here"}),
        ),
    )
    .await;
    let (s2, b2, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/login",
            &[],
            json!({"username": unique_email("ghost"), "password": "wrong password here"}),
        ),
    )
    .await;
    assert_eq!(s1, StatusCode::UNAUTHORIZED);
    assert_eq!(s1, s2);
    assert_eq!(b1, b2);
}

#[tokio::test]
async fn login_is_rate_limited_per_account() {
    let h = setup().await;
    let (_, email) = make_account(&h, "rl", &[Role::Viewer]).await;
    let bad = json!({"username": email, "password": "wrong password here"});
    for _ in 0..5 {
        let (s, _, _) = send(&h.app, json_req("POST", "/v1/auth/login", &[], bad.clone())).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    let (s, body, _) = send(&h.app, json_req("POST", "/v1/auth/login", &[], bad)).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], "rate_limited");
}

#[tokio::test]
async fn privileged_login_is_pending_until_totp_enrolled_and_confirmed() {
    let h = setup().await;
    let (_, email) = make_account(&h, "admin", &[Role::Admin]).await;
    let (status, body, cookie) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/login",
            &[],
            json!({"username": email, "password": PASS}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "enrolment_required");
    let cookie = cookie.unwrap();
    let pair = cookie_pair(&cookie);
    let csrf = body["csrf_token"].as_str().unwrap().to_string();

    // A pending session cannot reach an operational route.
    let (s, err, _) = send(
        &h.app,
        get("/v1/index/current", &[("cookie", pair.clone())]),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(err["code"], "mfa_required");

    // It can start enrolment, which returns the secret once.
    let (s, enrol, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/totp/enrol",
            &[("cookie", pair.clone()), ("x-csrf-token", csrf.clone())],
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "enrol: {enrol}");
    let b32 = enrol["secret_base32"].as_str().unwrap();
    let secret = totp_rs::Secret::Encoded(b32.to_string())
        .to_bytes()
        .unwrap();

    // Confirm with the code valid now, which also completes MFA for this session.
    let code = totp::code_at(&secret, &email, NOW as u64);
    let (s, confirmed, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/totp/confirm",
            &[("cookie", pair.clone()), ("x-csrf-token", csrf.clone())],
            json!({"code": code}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "confirm: {confirmed}");
    assert_eq!(confirmed["status"], "enrolled");

    // H1: the secret is shown once, at enrolment. It must not come back on any later response.
    assert!(
        !confirmed.to_string().contains(b32),
        "secret returned by confirm"
    );
    let (s, me, _) = send(&h.app, get("/v1/auth/me", &[("cookie", pair)])).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(me["mfa_verified"], true);
    assert!(
        !me.to_string().contains(b32),
        "secret returned by /v1/auth/me"
    );
}

#[tokio::test]
async fn enrolled_admin_signs_in_with_mfa_and_codes_cannot_replay() {
    let h = setup().await;
    let (_, email) = make_account(&h, "admin", &[Role::Admin]).await;
    // Enrol via the pending session, as in the previous test.
    let (_, body, cookie) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/login",
            &[],
            json!({"username": email, "password": PASS}),
        ),
    )
    .await;
    let pair = cookie_pair(&cookie.unwrap());
    let csrf = body["csrf_token"].as_str().unwrap().to_string();
    let (_, enrol, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/totp/enrol",
            &[("cookie", pair.clone()), ("x-csrf-token", csrf.clone())],
            json!({}),
        ),
    )
    .await;
    let secret = totp_rs::Secret::Encoded(enrol["secret_base32"].as_str().unwrap().to_string())
        .to_bytes()
        .unwrap();
    let code = totp::code_at(&secret, &email, NOW as u64);
    let (s, _, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/totp/confirm",
            &[("cookie", pair.clone()), ("x-csrf-token", csrf.clone())],
            json!({"code": code}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // Next sign-in: password gives a pending session; MFA completes it.
    h.clock.advance(30);
    let (_, body, cookie) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/login",
            &[],
            json!({"username": email, "password": PASS}),
        ),
    )
    .await;
    assert_eq!(body["status"], "mfa_required");
    let pair = cookie_pair(&cookie.unwrap());
    let csrf = body["csrf_token"].as_str().unwrap().to_string();
    let next = totp::code_at(&secret, &email, (NOW + 30) as u64);
    let (s, ok, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/mfa",
            &[("cookie", pair.clone()), ("x-csrf-token", csrf.clone())],
            json!({"code": next.clone()}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "mfa: {ok}");
    assert_eq!(ok["status"], "signed_in");

    // The same code, reused in a new session, is refused.
    let (_, body2, cookie2) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/login",
            &[],
            json!({"username": email, "password": PASS}),
        ),
    )
    .await;
    let pair2 = cookie_pair(&cookie2.unwrap());
    let csrf2 = body2["csrf_token"].as_str().unwrap().to_string();
    let (s, _, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/mfa",
            &[("cookie", pair2), ("x-csrf-token", csrf2)],
            json!({"code": next}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "replayed code must be refused");
}

#[tokio::test]
async fn wrong_mfa_code_is_refused() {
    let h = setup().await;
    let (_, email) = make_account(&h, "admin", &[Role::Admin]).await;
    let (_, body, cookie) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/login",
            &[],
            json!({"username": email, "password": PASS}),
        ),
    )
    .await;
    let pair = cookie_pair(&cookie.unwrap());
    let csrf = body["csrf_token"].as_str().unwrap().to_string();
    let (_, enrol, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/totp/enrol",
            &[("cookie", pair.clone()), ("x-csrf-token", csrf.clone())],
            json!({}),
        ),
    )
    .await;
    let secret = totp_rs::Secret::Encoded(enrol["secret_base32"].as_str().unwrap().to_string())
        .to_bytes()
        .unwrap();
    let real = totp::code_at(&secret, &email, NOW as u64);
    let wrong = if real == "000000" { "111111" } else { "000000" };
    let (s, _, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/totp/confirm",
            &[("cookie", pair), ("x-csrf-token", csrf)],
            json!({"code": wrong}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn role_separation_admin_is_not_a_wildcard() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::Admin], true).await;
    let (status, body, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/hazard/units/1/evaluate",
            &bearer(&token),
            json!({"level_m": 1.0, "evaluated_at": 1}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");
}

#[tokio::test]
async fn cookie_write_without_csrf_is_refused() {
    let h = setup().await;
    let (_, email) = make_account(&h, "csrf", &[Role::Viewer]).await;
    let (_, body, cookie) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/login",
            &[],
            json!({"username": email, "password": PASS}),
        ),
    )
    .await;
    let pair = cookie_pair(&cookie.unwrap());
    let csrf = body["csrf_token"].as_str().unwrap().to_string();
    let (s, _, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/logout",
            &[("cookie", pair.clone())],
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/logout",
            &[("cookie", pair), ("x-csrf-token", csrf)],
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn logout_revokes_the_session() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::Viewer], true).await;
    let (s, _, _) = send(&h.app, get("/v1/auth/me", &bearer(&token))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = send(
        &h.app,
        json_req("POST", "/v1/auth/logout", &bearer(&token), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = send(&h.app, get("/v1/auth/me", &bearer(&token))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn deactivation_ends_every_session() {
    let h = setup().await;
    let (id, token) = session_for(&h, &[Role::Viewer], true).await;
    let (s, _, _) = send(&h.app, get("/v1/auth/me", &bearer(&token))).await;
    assert_eq!(s, StatusCode::OK);
    accounts::set_active(&h.state.auth.db, id, false)
        .await
        .unwrap();
    let (s, _, _) = send(&h.app, get("/v1/auth/me", &bearer(&token))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn sensitive_route_refuses_without_fresh_step_up() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::Admin], true).await;
    let (s, body, _) = send(
        &h.app,
        json_req("POST", "/v1/audit/events", &bearer(&token), json!({"actor":"x","action":"y","detail":"z","correlation_id":"c","occurred_at_unix":1})),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "step_up_required");
}

#[tokio::test]
async fn role_change_takes_effect_on_next_request() {
    let h = setup().await;
    let (id, token) = session_for(&h, &[Role::Viewer], true).await;
    let (s, _, _) = send(&h.app, get("/v1/alerts/1", &bearer(&token))).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "viewer must not read alerts");
    // Grant AlertApprover directly in the database: the session must see it at once.
    let c = h.state.auth.db.get().await.unwrap();
    c.execute(
        "INSERT INTO user_roles (user_id, role) VALUES ($1, 'alert_approver')",
        &[&id],
    )
    .await
    .unwrap();
    let (s, _, _) = send(&h.app, get("/v1/alerts/1", &bearer(&token))).await;
    assert_ne!(
        s,
        StatusCode::FORBIDDEN,
        "granted role must apply without re-login"
    );
}

#[tokio::test]
async fn approver_identity_comes_from_session_and_two_person_rule_holds() {
    let h = setup().await;
    let (req_id, req_token) = session_for(&h, &[Role::AlertApprover], true).await;
    let unit_id = make_unit(&h).await;
    let (s, created, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/alerts",
            &bearer(&req_token),
            json!({"unit_id": unit_id, "level": "WARNING", "requester_id": 999999}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "create: {created}");
    let alert_id = created["id"].as_i64().unwrap();
    assert_eq!(
        created["requester_id"],
        json!(req_id),
        "requester is the session account, not the body"
    );

    // Requester cannot approve their own alert, even with the body claiming someone else.
    step_up(&h, &req_token, "POST /v1/alerts/:id/approve").await;
    let (s, _, _) = send(
        &h.app,
        json_req(
            "POST",
            &format!("/v1/alerts/{alert_id}/approve"),
            &bearer(&req_token),
            json!({"actor_id": 424242}),
        ),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::FORBIDDEN,
        "requester must not approve own alert"
    );

    // A different approver succeeds; the body's actor_id is ignored.
    let (_, other_token) = session_for(&h, &[Role::AlertApprover], true).await;
    step_up(&h, &other_token, "POST /v1/alerts/:id/approve").await;
    let (s, approved, _) = send(
        &h.app,
        json_req(
            "POST",
            &format!("/v1/alerts/{alert_id}/approve"),
            &bearer(&other_token),
            json!({"actor_id": req_id}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "approve: {approved}");
    assert_eq!(approved["state"], "approved_shadow");
}

#[tokio::test]
async fn token_storage_is_hashed() {
    // The database must never hold a usable session token.
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::Viewer], true).await;
    let c = h.state.auth.db.get().await.unwrap();
    let n: i64 = c
        .query_one(
            "SELECT count(*) FROM sessions WHERE token_hash = $1",
            &[&token],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(n, 0, "raw token must not be stored");
    let n: i64 = c
        .query_one(
            "SELECT count(*) FROM sessions WHERE token_hash = $1",
            &[&hash_token(&token)],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(n, 1);
}
