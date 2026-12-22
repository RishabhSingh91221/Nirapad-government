//! Passkey registration and action-bound step-up, driven through real WebAuthn ceremonies
//! with a software authenticator, against PostgreSQL.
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
use nirapad_server::identity::passkeys;
use nirapad_server::identity::session::issue_token;
use nirapad_server::identity::sessions;
use nirapad_server::identity::DEFAULT_TTL_SECS;
use serde_json::{json, Value};
use tower::ServiceExt;
use webauthn_authenticator_rs::{softpasskey::SoftPasskey, WebauthnAuthenticator};
use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse};
use webauthn_rs_proto::ResidentKeyRequirement;

const NOW: i64 = 1_800_000_000;
const PASS: &str = "correct horse battery staple";
const RP_ID: &str = "localhost";
const ORIGIN: &str = "https://localhost:8443";
const APPROVE: &str = "POST /v1/alerts/:id/approve";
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
    let clock = FixedClock::new(NOW);
    let mut state = AppState::with_options(
        pool,
        Arc::new(clock),
        DEFAULT_TTL_SECS,
        vec!["127.0.0.1".into()],
        None,
    );
    let w = passkeys::build(RP_ID, ORIGIN).expect("relying party");
    state.auth = state.auth.clone().with_webauthn(w);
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

/// Session for a fresh account. `mfa_verified` mirrors a completed TOTP sign-in.
async fn session_for(h: &Harness, roles: &[Role], mfa_verified: bool) -> (i64, String) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let email = format!("pk{}{}@test.in", std::process::id(), n);
    let id = accounts::create(&h.state.auth.db, &email, PASS, roles)
        .await
        .expect("account");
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

fn json_req(method: &str, uri: &str, token: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn get(uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

async fn send(app: &Router, mut req: Request<Body>) -> (StatusCode, Value) {
    req.extensions_mut().insert(ConnectInfo(fresh_addr()));
    let resp = app.clone().oneshot(req).await.expect("infallible service");
    let status = resp.status();
    let bytes = hyper::body::to_bytes(resp.into_body()).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn origin() -> url::Url {
    url::Url::parse(ORIGIN).unwrap()
}

/// Software authenticator for tests. It falsifies the user-verification flag, since a software
/// token cannot verify a person. Production authenticators are not affected.
fn software_authenticator() -> WebauthnAuthenticator<SoftPasskey> {
    WebauthnAuthenticator::new(SoftPasskey::new(true))
}

/// The software authenticator cannot hold discoverable (resident) keys. The test relaxes that one
/// field before handing the options to it. The server's own options are not changed.
fn relax_for_software(options: &mut CreationChallengeResponse) {
    if let Some(sel) = options.public_key.authenticator_selection.as_mut() {
        sel.resident_key = Some(ResidentKeyRequirement::Discouraged);
        sel.require_resident_key = false;
    }
}

/// Registers a software passkey for the session and returns the authenticator that holds it.
async fn register_passkey(h: &Harness, token: &str) -> WebauthnAuthenticator<SoftPasskey> {
    let (s, start) = send(
        &h.app,
        json_req("POST", "/v1/auth/passkeys/register/start", token, json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "register start: {start}");
    let mut options: CreationChallengeResponse =
        serde_json::from_value(start["options"].clone()).unwrap();
    relax_for_software(&mut options);
    let mut auth = software_authenticator();
    let credential = auth
        .do_registration(origin(), options)
        .expect("authenticator registers");
    let (s, body) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/passkeys/register/finish",
            token,
            json!({ "ceremony": start["ceremony"], "credential": credential }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "register finish: {body}");
    auth
}

/// Runs a step-up ceremony for `action` and returns the finish response.
async fn step_up_with(
    h: &Harness,
    token: &str,
    auth: &mut WebauthnAuthenticator<SoftPasskey>,
    action: &str,
) -> (StatusCode, Value) {
    let (s, start) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/step-up/start",
            token,
            json!({ "action": action }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "step-up start: {start}");
    let options: RequestChallengeResponse =
        serde_json::from_value(start["options"].clone()).unwrap();
    let assertion = auth
        .do_authentication(origin(), options)
        .expect("authenticator asserts");
    send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/step-up/finish",
            token,
            json!({ "ceremony": start["ceremony"], "credential": assertion }),
        ),
    )
    .await
}

#[tokio::test]
async fn passkey_registration_then_step_up_unlocks_the_bound_route_once() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::AlertApprover], true).await;
    let mut auth = register_passkey(&h, &token).await;

    let (s, listed) = send(&h.app, get("/v1/auth/passkeys", &token)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(listed["passkeys"].as_array().unwrap().len(), 1);

    // Without step-up the approve route refuses.
    let (s, body) = send(
        &h.app,
        json_req("POST", "/v1/alerts/999999/approve", &token, json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "step_up_required");

    let (s, done) = step_up_with(&h, &token, &mut auth, APPROVE).await;
    assert_eq!(s, StatusCode::OK, "step-up finish: {done}");
    assert_eq!(done["action"], APPROVE);

    // The step-up now passes the gate (the handler then answers for the missing alert).
    let (s, body) = send(
        &h.app,
        json_req("POST", "/v1/alerts/999999/approve", &token, json!({})),
    )
    .await;
    assert_ne!(
        body["code"], "step_up_required",
        "step-up should pass the gate: {body}"
    );
    assert_ne!(s, StatusCode::FORBIDDEN, "gate passed");

    // Single use: the same step-up does not authorise a second call.
    let (_, body) = send(
        &h.app,
        json_req("POST", "/v1/alerts/999999/approve", &token, json!({})),
    )
    .await;
    assert_eq!(body["code"], "step_up_required");
}

#[tokio::test]
async fn concurrent_requests_cannot_reuse_one_step_up_assertion() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::AlertApprover], true).await;
    let mut auth = register_passkey(&h, &token).await;
    let (status, _) = step_up_with(&h, &token, &mut auth, APPROVE).await;
    assert_eq!(status, StatusCode::OK);

    let first = send(
        &h.app,
        json_req("POST", "/v1/alerts/999999/approve", &token, json!({})),
    );
    let second = send(
        &h.app,
        json_req("POST", "/v1/alerts/999999/approve", &token, json!({})),
    );
    let ((first_status, first_body), (second_status, second_body)) = tokio::join!(first, second);

    let step_up_refusals = [(first_status, &first_body), (second_status, &second_body)]
        .iter()
        .filter(|(status, body)| {
            *status == StatusCode::FORBIDDEN && body["code"] == "step_up_required"
        })
        .count();
    assert_eq!(
        step_up_refusals, 1,
        "exactly one concurrent request may consume the assertion: {first_body}, {second_body}"
    );
}

#[tokio::test]
async fn step_up_for_one_action_does_not_authorise_another() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::AlertApprover], true).await;
    let mut auth = register_passkey(&h, &token).await;

    let (s, _) = step_up_with(&h, &token, &mut auth, APPROVE).await;
    assert_eq!(s, StatusCode::OK);

    let (_, body) = send(
        &h.app,
        json_req("POST", "/v1/alerts/999999/reject", &token, json!({})),
    )
    .await;
    assert_eq!(
        body["code"], "step_up_required",
        "reject must not ride on an approve step-up"
    );
}

#[tokio::test]
async fn step_up_start_refuses_a_route_that_needs_no_step_up() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::AlertApprover], true).await;
    let _auth = register_passkey(&h, &token).await;
    let (s, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/step-up/start",
            &token,
            json!({ "action": "GET /v1/auth/me" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn replayed_step_up_finish_is_refused() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::AlertApprover], true).await;
    let mut auth = register_passkey(&h, &token).await;

    let (_, start) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/step-up/start",
            &token,
            json!({ "action": APPROVE }),
        ),
    )
    .await;
    let options: RequestChallengeResponse =
        serde_json::from_value(start["options"].clone()).unwrap();
    let assertion = auth.do_authentication(origin(), options).unwrap();
    let body = json!({ "ceremony": start["ceremony"], "credential": assertion });

    let (s1, _) = send(
        &h.app,
        json_req("POST", "/v1/auth/step-up/finish", &token, body.clone()),
    )
    .await;
    assert_eq!(s1, StatusCode::OK);
    let (s2, _) = send(
        &h.app,
        json_req("POST", "/v1/auth/step-up/finish", &token, body),
    )
    .await;
    assert_eq!(s2, StatusCode::BAD_REQUEST, "a ceremony is single use");
}

#[tokio::test]
async fn assertion_from_another_accounts_passkey_is_refused_by_the_server() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::AlertApprover], true).await;
    let _own = register_passkey(&h, &token).await;
    let (_, other_token) = session_for(&h, &[Role::AlertApprover], true).await;
    let mut other = register_passkey(&h, &other_token).await;

    // Our challenge, but the allow-list names the other account's credential, which the
    // authenticator really holds. The server must refuse it because the credential is not ours.
    let (s, start) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/step-up/start",
            &token,
            json!({ "action": APPROVE }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, other_start) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/step-up/start",
            &other_token,
            json!({ "action": APPROVE }),
        ),
    )
    .await;
    let other_opts: RequestChallengeResponse =
        serde_json::from_value(other_start["options"].clone()).unwrap();
    let mut options: RequestChallengeResponse =
        serde_json::from_value(start["options"].clone()).unwrap();
    options.public_key.allow_credentials = other_opts.public_key.allow_credentials;
    let assertion = other
        .do_authentication(origin(), options)
        .expect("other account signs");

    let (s, body) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/step-up/finish",
            &token,
            json!({ "ceremony": start["ceremony"], "credential": assertion }),
        ),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::FORBIDDEN,
        "foreign passkey must not step up: {body}"
    );
}

#[tokio::test]
async fn privileged_session_without_mfa_cannot_register_a_passkey() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::Admin], false).await;
    let (s, body) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/passkeys/register/start",
            &token,
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "mfa_required");
}

#[tokio::test]
async fn revoked_passkey_cannot_step_up_and_no_passkeys_is_a_conflict() {
    let h = setup().await;
    let (account, token) = session_for(&h, &[Role::AlertApprover], true).await;
    let mut auth = register_passkey(&h, &token).await;

    let (_, listed) = send(&h.app, get("/v1/auth/passkeys", &token)).await;
    let id = listed["passkeys"][0]["id"].as_i64().unwrap();
    // Revoking is itself a step-up action, so step up first.
    let (s, _) = step_up_with(&h, &token, &mut auth, "POST /v1/auth/passkeys/:id/revoke").await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = send(
        &h.app,
        json_req(
            "POST",
            &format!("/v1/auth/passkeys/{id}/revoke"),
            &token,
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let (s, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/step-up/start",
            &token,
            json!({ "action": APPROVE }),
        ),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::CONFLICT,
        "no active passkey for account {account}"
    );
}

#[tokio::test]
async fn expired_ceremony_is_refused() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::AlertApprover], true).await;
    let mut auth = register_passkey(&h, &token).await;
    let (_, start) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/step-up/start",
            &token,
            json!({ "action": APPROVE }),
        ),
    )
    .await;
    let options: RequestChallengeResponse =
        serde_json::from_value(start["options"].clone()).unwrap();
    let assertion = auth.do_authentication(origin(), options).unwrap();

    // Ceremonies last five minutes. Age this one past its expiry relative to the fixed clock.
    let c = h.state.auth.db.get().await.unwrap();
    c.execute(
        "UPDATE webauthn_challenges SET expires_at = to_timestamp($1::bigint) WHERE challenge = $2",
        &[&(NOW - 1), &start["ceremony"].as_str().unwrap()],
    )
    .await
    .unwrap();
    drop(c);

    let (s, _) = send(
        &h.app,
        json_req(
            "POST",
            "/v1/auth/step-up/finish",
            &token,
            json!({ "ceremony": start["ceremony"], "credential": assertion }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}
