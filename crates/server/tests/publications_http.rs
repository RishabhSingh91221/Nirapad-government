//! Reply B (reply 6): PRATIVEDAN publications through the full router and route gate. Covers
//! small-cell and complementary suppression on real published data, GeoJSON in RFC 7946 order with
//! PostGIS boundaries, the XLSX and PDF renderings with the shadow banner, the role, step-up and
//! scope gates, the Prometheus endpoint and the generated OpenAPI document.
//! Requires TEST_DATABASE_URL (runtime role) and TEST_MIGRATION_URL (owner role).

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, HeaderMap, Request, StatusCode},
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
            "code": format!("publication_source_{}", tag()),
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
            "evidence_ref": "https://evidence.test/publication",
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

/// Three units: A has 2 rows (below the default threshold of 5), B has 9 and C has 11.
fn three_units(t: &str) -> [(String, usize); 3] {
    [
        (format!("A{t}"), 2),
        (format!("B{t}"), 9),
        (format!("C{t}"), 11),
    ]
}

fn borrow(units: &[(String, usize)]) -> Vec<(&str, usize)> {
    units.iter().map(|(u, n)| (u.as_str(), *n)).collect()
}

#[tokio::test]
async fn small_cells_are_hidden_and_the_complement_protects_them() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let t = tag();
    let units = three_units(&t);
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &borrow(&units)).await;

    let (s, created) = create_publication(&h, &admin, version, None).await;
    assert_eq!(s, StatusCode::OK, "{created}");
    assert_eq!(created["threshold"], json!(5), "the default threshold is 5");
    assert_eq!(created["primary_suppressed"], json!(1));
    assert_eq!(created["complementary_suppressed"], json!(1));
    assert_eq!(created["mode"], json!("shadow"));

    let id = created["id"].as_i64().unwrap();
    let (s, stored) = send(
        &h.app,
        "GET",
        &format!("/v1/reports/publications/{id}"),
        &admin,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    let features = stored["features"].as_array().unwrap();
    let find = |code: &str| {
        features
            .iter()
            .find(|f| f["unit_code"] == json!(code))
            .unwrap()
            .clone()
    };
    let a = find(&units[0].0);
    let b = find(&units[1].0);
    let c = find(&units[2].0);
    assert_eq!(a["value"], Value::Null);
    assert_eq!(a["reason"], json!("primary"));
    assert_eq!(
        b["value"],
        Value::Null,
        "the smallest visible cell is hidden as a complement"
    );
    assert_eq!(b["reason"], json!("complementary"));
    assert_eq!(c["value"], json!(11), "the largest cell stays visible");
    assert_eq!(c["reason"], Value::Null);
}

#[tokio::test]
async fn a_single_suppressed_unit_withholds_the_total_from_publication_exports() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, creator) = session_for(&h, &[Role::Admin]).await;
    let (_, approver) = session_for(&h, &[Role::Admin]).await;
    let unit = format!("ONLY{}", tag());
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &[(&unit, 2)]).await;

    let (status, created) = create_publication(&h, &creator, version, None).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let caveats = created["caveat_lines"].as_array().unwrap();
    assert!(
        caveats
            .iter()
            .any(|line| line.as_str() == Some("coverage: 1 units, total withheld")),
        "a single small cell has no safe complementary cell: {caveats:?}"
    );
    assert!(
        caveats
            .iter()
            .all(|line| !line.as_str().unwrap().contains("2 rows")),
        "the total would reveal the suppressed cell"
    );

    let id = created["id"].as_i64().unwrap();
    publish_publication(&h, &approver, id).await;
    let (status, headers, body) = raw(
        &h.app,
        &format!("/v1/reports/publications/{id}/geojson"),
        Some(&creator),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/geo+json");
    let doc: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        doc["properties"]["caveat_7"],
        json!("coverage: 1 units, total withheld")
    );
    assert_eq!(doc["features"][0]["properties"]["count"], Value::Null);
}

#[tokio::test]
async fn geojson_is_rfc_7946_longitude_first_and_hides_small_counts() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let t = tag();
    let units = three_units(&t);
    // Boundary for unit C only: longitude 78, latitude 25 (Varanasi district scale, not a real map).
    let geo = owner();
    geo.get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO geo_units (code, name_en, level, geom)
             VALUES ($1, 'Test district', 'district',
                     ST_GeomFromText('MULTIPOLYGON(((78 25,78.1 25,78.1 25.1,78 25.1,78 25)))', 4326))",
            &[&units[2].0],
        )
        .await
        .unwrap();
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &borrow(&units)).await;
    let (_, created) = create_publication(&h, &admin, version, None).await;
    let (_, checker) = session_for(&h, &[Role::Admin]).await;
    publish_publication(&h, &checker, created["id"].as_i64().unwrap()).await;
    let id = created["id"].as_i64().unwrap();

    let (s, headers, body) = raw(
        &h.app,
        &format!("/v1/reports/publications/{id}/geojson"),
        Some(&admin),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/geo+json");
    let doc: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["type"], json!("FeatureCollection"));
    assert!(doc.get("crs").is_none(), "RFC 7946 has no crs member");
    assert_eq!(
        doc["properties"]["caveat_0"],
        json!("classification: internal")
    );

    let features = doc["features"].as_array().unwrap();
    let feature = |code: &str| {
        features
            .iter()
            .find(|f| f["properties"]["unit_code"] == json!(code))
            .unwrap()
            .clone()
    };
    let hidden = feature(&units[0].0);
    assert_eq!(hidden["properties"]["count"], Value::Null);
    assert_eq!(hidden["properties"]["suppressed"], json!(true));
    assert_eq!(
        hidden["geometry"],
        Value::Null,
        "no boundary on record means null geometry"
    );

    let shown = feature(&units[2].0);
    assert_eq!(
        shown["properties"]["count"],
        json!(11),
        "counts are numbers, not strings"
    );
    let position = &shown["geometry"]["coordinates"][0][0][0];
    assert_eq!(position[0].as_f64(), Some(78.0), "longitude comes first");
    assert_eq!(position[1].as_f64(), Some(25.0), "latitude comes second");
}

#[tokio::test]
async fn xlsx_and_pdf_carry_the_shadow_banner_and_the_caveats() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let t = tag();
    let units = three_units(&t);
    let (version, _) = seed(&h, &uploader, &publisher, "public", &borrow(&units)).await;
    let (_, created) = create_publication(&h, &admin, version, None).await;
    let (_, checker) = session_for(&h, &[Role::Admin]).await;
    publish_publication(&h, &checker, created["id"].as_i64().unwrap()).await;
    let id = created["id"].as_i64().unwrap();

    let (s, headers, xlsx) = raw(
        &h.app,
        &format!("/v1/reports/publications/{id}/xlsx"),
        Some(&admin),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        headers[header::CONTENT_TYPE],
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    assert!(xlsx.starts_with(b"PK\x03\x04"), "an XLSX is a ZIP archive");
    assert!(
        contains(&xlsx, BANNER.as_bytes()),
        "the banner is in the workbook"
    );
    assert!(contains(&xlsx, b"classification: public"));
    assert!(
        contains(&xlsx, b"suppressed"),
        "hidden counts are labelled, not blank"
    );

    let (s, headers, pdf) = raw(
        &h.app,
        &format!("/v1/reports/publications/{id}/pdf"),
        Some(&admin),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/pdf");
    assert!(pdf.starts_with(b"%PDF-1.4"));
    assert!(
        contains(&pdf, BANNER.as_bytes()),
        "the banner is on the PDF page"
    );
    assert!(pdf.ends_with(b"%%EOF\n"));
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[tokio::test]
async fn creating_a_publication_needs_an_export_role_and_a_fresh_step_up() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let t = tag();
    let units = three_units(&t);
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &borrow(&units)).await;

    let (_, viewer) = session_for(&h, &[Role::Viewer]).await;
    let (s, _) = send(
        &h.app,
        "POST",
        "/v1/reports/publications",
        &viewer,
        Some(json!({"dataset_code": "water_level_readings", "version_no": version})),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "a viewer cannot publish");

    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/reports/publications",
        &admin,
        Some(json!({"dataset_code": "water_level_readings", "version_no": version})),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], json!("step_up_required"));

    let (s, _) = create_publication(&h, &admin, version, None).await;
    assert_eq!(s, StatusCode::OK, "the step-up was issued for this route");
    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/reports/publications",
        &admin,
        Some(json!({"dataset_code": "water_level_readings", "version_no": version})),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "the step-up was consumed");
    assert_eq!(body["code"], json!("step_up_required"));
}

#[tokio::test]
async fn a_data_steward_cannot_publish_data_with_no_stated_coverage() {
    let h = setup().await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let t = tag();
    let units = three_units(&t);
    let (version, _) = seed(&h, &uploader, &publisher, "internal", &borrow(&units)).await;

    let (_, steward) = session_for(&h, &[Role::DataSteward]).await;
    let (s, _) = create_publication(&h, &steward, version, None).await;
    assert_eq!(
        s,
        StatusCode::FORBIDDEN,
        "data with no coverage is visible only to administrators (fail closed)"
    );
}

#[tokio::test]
async fn an_over_large_threshold_and_an_unknown_version_are_refused() {
    let h = setup().await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (s, _) = create_publication(&h, &admin, 1, Some(5000)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = create_publication(&h, &admin, 999_999, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn metrics_need_an_admin_or_auditor_session() {
    let h = setup().await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (_, steward) = session_for(&h, &[Role::DataSteward]).await;

    // An anonymous scrape is refused.
    let (s, _, _) = raw(&h.app, "/metrics", None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, _) = raw(&h.app, "/metrics", Some(&steward)).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "a data steward cannot scrape");

    // A request to a publication route is counted under its route template.
    let _ = create_publication(&h, &admin, 999_998, None).await;
    let (s, headers, body) = raw(&h.app, "/metrics", Some(&admin)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/plain"));
    let text = String::from_utf8(body).unwrap();
    assert!(text.contains("nirapad_outbox_pending "));
    assert!(text.contains("nirapad_shadow_notifications_recorded "));
    // Refused requests are counted too: the unauthenticated and the data steward scrapes above
    // were refused by the authorization gate, and they appear under the route template.
    assert!(
        text.contains("route=\"/metrics\",status=\"401\""),
        "a gate refusal (401) is counted: {text}"
    );
    assert!(
        text.contains("route=\"/metrics\",status=\"403\""),
        "a gate refusal (403) is counted: {text}"
    );
    assert!(
        text.contains("route=\"/v1/reports/publications\""),
        "the publication route is counted by its template: {text}"
    );
}

#[tokio::test]
async fn the_generated_api_description_lists_publication_routes_with_their_roles() {
    let h = setup().await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let (s, _, body) = raw(&h.app, "/v1/openapi.json", Some(&admin)).await;
    assert_eq!(s, StatusCode::OK);
    let doc: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["openapi"], json!("3.0.3"));
    let post = &doc["paths"]["/v1/reports/publications"]["post"];
    assert_eq!(post["x-step-up"], json!("required"));
    assert_eq!(post["x-required-roles"], json!(["data_steward", "admin"]));
    assert!(doc["paths"]["/v1/reports/publications/{id}/pdf"]["get"].is_object());
}

#[tokio::test]
async fn restricted_data_is_staged_but_never_published() {
    let h = setup().await;
    let source_id = licensed_source(&h).await;
    let (_, uploader) = session_for(&h, &[Role::DataSteward]).await;
    let (_, publisher) = session_for(&h, &[Role::DataSteward]).await;
    let csv = format!("unit_code,level_m,observed_on\nR{},1.2,2024-06-01\n", tag());
    let (s, up) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        &uploader,
        Some(json!({
            "filename": format!("restricted{}.csv", tag()),
            "content_base64": STANDARD.encode(csv),
            "classification": "restricted",
            "source_id": source_id,
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{up}");
    let id = up["id"].as_i64().unwrap();
    step_up(&h, &publisher, "POST /v1/uploads/:id/review").await;
    let (review_status, review) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{id}/review"),
        &publisher,
        Some(json!({
            "decision": "approved",
            "reason": "reviewed restricted data fixture"
        })),
    )
    .await;
    assert_eq!(review_status, StatusCode::OK, "{review}");
    step_up(&h, &publisher, "POST /v1/uploads/:id/publish").await;
    let (s, body) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{id}/publish"),
        &publisher,
        Some(json!({})),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::FORBIDDEN,
        "restricted data is not published: {body}"
    );
}
