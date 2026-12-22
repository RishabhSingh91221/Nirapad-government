//! Item 13 (reply C): a real audit chain built through the HTTP routes, verified by the audit
//! verifier library. Expects exit 0 on the chain as written, and non-zero after one byte of a
//! stored row is altered. Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner).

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
use nirapad_audit_verifier::{chain_to_jsonl, verify_text, EXIT_INVALID, EXIT_VERIFIED};
use nirapad_server::app::{build_router_with_state, AppState};
use nirapad_server::audit::PgAuditStore;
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

/// Serialises the whole stored chain the way an export does, for the verifier.
async fn export_jsonl(h: &Harness) -> String {
    let store = PgAuditStore::new(h.state.auth.db.clone());
    let records = store.all_records().await.expect("export");
    chain_to_jsonl(&records)
}

/// Runs the verifier library on an export and returns its exit code.
fn exit_code_of(chain_text: &str) -> i32 {
    let report = verify_text(chain_text, None, b"").expect("input is well formed");
    report.exit_code()
}

#[tokio::test]
async fn real_chain_built_over_http_verifies_then_fails_after_one_byte_changes() {
    let h = setup().await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (_, auditor) = session_for(&h, &[Role::Auditor]).await;

    // Build the chain through the append route. Each call needs a fresh step-up.
    let mut seqs = Vec::new();
    for i in 0..3 {
        step_up(&h, &admin, "POST /v1/audit/events").await;
        let (s, body) = send(
            &h.app,
            "POST",
            "/v1/audit/events",
            &admin,
            Some(json!({
                "actor": "test:reply-c",
                "action": "audit.verifier.probe",
                "detail": format!("{{\"n\":{i}}}"),
                "correlation_id": format!("00000000-0000-4000-8000-00000000000{i}"),
                "occurred_at_unix": NOW + i as i64,
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{body}");
        seqs.push(body["seq"].as_u64().expect("seq"));
    }
    assert!(
        seqs.windows(2).all(|w| w[1] == w[0] + 1),
        "sequence is contiguous"
    );

    // The route's own verification agrees.
    step_up(&h, &auditor, "POST /v1/audit/verify").await;
    let (s, body) = send(&h.app, "POST", "/v1/audit/verify", &auditor, None).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["valid"], json!(true));

    // Verifier on the real export: exit 0.
    let clean = export_jsonl(&h).await;
    let clean_exit = exit_code_of(&clean);
    assert_eq!(clean_exit, EXIT_VERIFIED, "real chain must verify");

    // Alter one byte of one stored row (the owner disables the append-only trigger, as in
    // audit_pg.rs), export again: exit non-zero. The original byte is then restored.
    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let c = owner.get().await.unwrap();
    let target = *seqs.last().unwrap() as i64;
    let original: String = c
        .query_one("SELECT detail FROM audit_events WHERE seq = $1", &[&target])
        .await
        .unwrap()
        .get(0);
    c.batch_execute("ALTER TABLE audit_events DISABLE TRIGGER USER")
        .await
        .unwrap();
    c.execute(
        "UPDATE audit_events SET detail = overlay(detail placing 'Z' from 2 for 1) WHERE seq = $1",
        &[&target],
    )
    .await
    .unwrap();
    let tampered = export_jsonl(&h).await;
    let tampered_exit = exit_code_of(&tampered);
    c.execute(
        "UPDATE audit_events SET detail = $2 WHERE seq = $1",
        &[&target, &original],
    )
    .await
    .unwrap();
    c.batch_execute("ALTER TABLE audit_events ENABLE TRIGGER USER")
        .await
        .unwrap();

    println!("audit-verifier exit codes: clean={clean_exit} altered_one_byte={tampered_exit}");
    assert_eq!(
        tampered_exit, EXIT_INVALID,
        "one altered byte must be detected"
    );
    assert_eq!(
        exit_code_of(&export_jsonl(&h).await),
        EXIT_VERIFIED,
        "restored chain verifies"
    );
}
