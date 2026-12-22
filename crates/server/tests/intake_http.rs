//! Reply 4 and 5 over HTTP: format inspection (XLSX sheets, shapefile records, NetCDF variables,
//! unknown formats), shadow notifications, catalogue search, dependency recalculation order on
//! publish, and an XLSX upload carried end to end through publication with date cells converted.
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
    format!("10.{}.{}.{}:4200", (n >> 16) & 255, (n >> 8) & 255, n & 255)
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
    let email = format!("intake{}@test.in", tag());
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

// ---- fixture builders (test-only; the parsers are exercised, not these writers) -------------

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            let mask = (c & 1).wrapping_neg();
            c = (c >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !c
}

/// A ZIP with stored (method 0) entries, local headers and a central directory.
fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&[0u8; 8]); // flags, method (stored), time, date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra length
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // made by
        central.extend_from_slice(&20u16.to_le_bytes()); // needed
        central.extend_from_slice(&[0u8; 8]); // flags, method, time, date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0u8; 12]); // extra, comment, disk, attributes
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// A workbook with the given sheet names. The first sheet holds the header and one dated row;
/// its observed_on cell uses style 1, a built-in date format.
fn xlsx_bytes(sheet_names: &[&str], observed_serial: &str, unit: &str) -> Vec<u8> {
    xlsx_bytes_with(sheet_names, observed_serial, unit, false, true)
}

/// As `xlsx_bytes`. `date1904` sets the workbook's 1904 date system; `with_styles` includes the
/// styles part, without which no cell can be known to be a date.
fn xlsx_bytes_with(
    sheet_names: &[&str],
    observed_serial: &str,
    unit: &str,
    date1904: bool,
    with_styles: bool,
) -> Vec<u8> {
    let workbook_sheets: String = sheet_names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            format!(
                r#"<sheet name="{n}" sheetId="{}" r:id="rId{}"/>"#,
                i + 1,
                i + 1
            )
        })
        .collect();
    let date_system = if date1904 {
        r#"<workbookPr date1904="1"/>"#
    } else {
        ""
    };
    let workbook = format!(
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{date_system}<sheets>{workbook_sheets}</sheets></workbook>"#
    );
    let rels: String = sheet_names
        .iter()
        .enumerate()
        .map(|(i, _)| {
            format!(
                r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{}.xml"/>"#,
                i + 1,
                i + 1
            )
        })
        .collect();
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
    );
    let sheet1 = format!(
        r#"<worksheet><sheetData>
             <row r="1"><c r="A1" t="inlineStr"><is><t>unit_code</t></is></c><c r="B1" t="inlineStr"><is><t>level_m</t></is></c><c r="C1" t="inlineStr"><is><t>observed_on</t></is></c></row>
             <row r="2"><c r="A2" t="inlineStr"><is><t>{unit}</t></is></c><c r="B2"><v>1.5</v></c><c r="C2" s="1"><v>{observed_serial}</v></c></row>
           </sheetData></worksheet>"#
    );
    let sheet_other = r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>note</t></is></c></row></sheetData></worksheet>"#;
    let styles = r#"<styleSheet><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>"#;

    let mut parts: Vec<(String, Vec<u8>)> = vec![
        ("xl/workbook.xml".into(), workbook.into_bytes()),
        ("xl/_rels/workbook.xml.rels".into(), rels.into_bytes()),
    ];
    if with_styles {
        parts.push(("xl/styles.xml".into(), styles.as_bytes().to_vec()));
    }
    for i in 0..sheet_names.len() {
        let body = if i == 0 {
            sheet1.clone()
        } else {
            sheet_other.to_string()
        };
        parts.push((
            format!("xl/worksheets/sheet{}.xml", i + 1),
            body.into_bytes(),
        ));
    }
    let refs: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    stored_zip(&refs)
}

/// A Shapefile main header plus `n` null-shape records (type 0), with the length made to match.
fn shapefile_bytes(n: u32) -> Vec<u8> {
    let total = 100 + 12 * n as usize;
    let mut b = vec![0u8; total];
    b[0..4].copy_from_slice(&9994i32.to_be_bytes());
    b[24..28].copy_from_slice(&((total / 2) as i32).to_be_bytes());
    b[28..32].copy_from_slice(&1000i32.to_le_bytes());
    b[32..36].copy_from_slice(&0i32.to_le_bytes()); // null shapes
    for i in 0..n as usize {
        let at = 100 + 12 * i;
        b[at..at + 4].copy_from_slice(&((i + 1) as i32).to_be_bytes());
        b[at + 4..at + 8].copy_from_slice(&2i32.to_be_bytes()); // 4 content bytes = 2 words
        b[at + 8..at + 12].copy_from_slice(&0i32.to_le_bytes());
    }
    b
}

fn nc_name(s: &str) -> Vec<u8> {
    let mut v = (s.len() as u32).to_be_bytes().to_vec();
    v.extend_from_slice(s.as_bytes());
    while v.len() % 4 != 0 {
        v.push(0);
    }
    v
}

/// Classic NetCDF: dimensions time (unlimited) and x (3); variable temp(time, x), double, with one
/// character attribute.
fn netcdf_bytes() -> Vec<u8> {
    let mut b = b"CDF\x01".to_vec();
    b.extend_from_slice(&0u32.to_be_bytes());
    b.extend_from_slice(&0x0Au32.to_be_bytes());
    b.extend_from_slice(&2u32.to_be_bytes());
    b.extend(nc_name("time"));
    b.extend_from_slice(&0u32.to_be_bytes());
    b.extend(nc_name("x"));
    b.extend_from_slice(&3u32.to_be_bytes());
    b.extend_from_slice(&[0u8; 8]);
    b.extend_from_slice(&0x0Bu32.to_be_bytes());
    b.extend_from_slice(&1u32.to_be_bytes());
    b.extend(nc_name("temp"));
    b.extend_from_slice(&2u32.to_be_bytes());
    b.extend_from_slice(&0u32.to_be_bytes());
    b.extend_from_slice(&1u32.to_be_bytes());
    b.extend_from_slice(&0x0Cu32.to_be_bytes());
    b.extend_from_slice(&1u32.to_be_bytes());
    b.extend(nc_name("units"));
    b.extend_from_slice(&2u32.to_be_bytes());
    b.extend_from_slice(&1u32.to_be_bytes());
    b.extend_from_slice(&[b'm', 0, 0, 0]);
    b.extend_from_slice(&6u32.to_be_bytes());
    b.extend_from_slice(&24u32.to_be_bytes());
    b.extend_from_slice(&0u32.to_be_bytes());
    b
}

async fn inspect(h: &Harness, token: &str, bytes: &[u8]) -> (StatusCode, Value) {
    send(
        &h.app,
        "POST",
        "/v1/ingest/inspect",
        token,
        Some(json!({ "content_base64": STANDARD.encode(bytes) })),
    )
    .await
}

// ---- inspection ------------------------------------------------------------------------------

#[tokio::test]
async fn inspect_lists_xlsx_sheet_names_in_workbook_order() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::DataSteward]).await;
    let file = xlsx_bytes(&["Readings", "Notes", "Stations"], "45444", "XL1");

    let (s, body) = inspect(&h, &token, &file).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["metadata"]["format"], json!("xlsx"));
    assert_eq!(
        body["metadata"]["sheets"],
        json!(["Readings", "Notes", "Stations"])
    );
    assert_eq!(body["shadow"]["dispatch"], json!(false));
}

/// A GeoPackage written by SQLite with 60 declared layers (see the fixture's generator script).
const SAMPLE_GPKG: &[u8] = include_bytes!("../../domain/tests/fixtures/sample.gpkg");

#[tokio::test]
async fn inspect_lists_geopackage_layers_from_gpkg_contents() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::DataSteward]).await;

    let (s, body) = inspect(&h, &token, SAMPLE_GPKG).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["metadata"]["format"], json!("geopackage"));
    let tables = body["metadata"]["tables"].as_array().expect("tables list");
    assert_eq!(tables.len(), 60);
    assert_eq!(tables[0]["table_name"], json!("layer_000"));
    assert_eq!(tables[59]["identifier"], json!("नदी स्तर"));
    assert_eq!(body["metadata"]["tables_truncated"], json!(false));
    assert_eq!(body["metadata"]["tables_error"], Value::Null);
    assert_eq!(body["shadow"]["dispatch"], json!(false));
}

#[tokio::test]
async fn inspect_keeps_the_geopackage_header_when_its_tables_cannot_be_read() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::DataSteward]).await;

    // Half the file: the header is intact, but the schema pages are not all there.
    let (s, body) = inspect(&h, &token, &SAMPLE_GPKG[..SAMPLE_GPKG.len() / 2]).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["metadata"]["format"], json!("geopackage"));
    assert_eq!(body["metadata"]["page_size"], json!(1024));
    assert_eq!(body["metadata"]["tables"], json!([]));
    assert!(body["metadata"]["tables_error"].is_string(), "{body}");
}

#[tokio::test]
async fn inspect_counts_shapefile_records() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::DomainAdmin]).await;

    let (s, body) = inspect(&h, &token, &shapefile_bytes(3)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["metadata"]["format"], json!("shapefile"));
    assert_eq!(body["metadata"]["record_count"], json!(3));
}

#[tokio::test]
async fn inspect_lists_netcdf_variables_and_dimensions() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::DataSteward]).await;

    let (s, body) = inspect(&h, &token, &netcdf_bytes()).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["metadata"]["format"], json!("netcdf"));
    let vars = body["metadata"]["variables"].as_array().expect("variables");
    assert_eq!(vars.len(), 1);
    assert_eq!(vars[0]["name"], json!("temp"));
    assert_eq!(vars[0]["dim_ids"], json!([0, 1]));
    assert_eq!(body["metadata"]["dimensions"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn inspect_refuses_an_unknown_format_with_422() {
    let h = setup().await;
    let (_, token) = session_for(&h, &[Role::DataSteward]).await;

    let (s, body) = inspect(&h, &token, b"plain text, not any supported format").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}

// ---- notifications ----------------------------------------------------------------------------

#[tokio::test]
async fn notification_refuses_a_contact_address_and_records_an_opaque_reference() {
    let h = setup().await;
    let (_, approver) = session_for(&h, &[Role::AlertApprover]).await;

    for recipient in ["+919812345678", "someone@example.in"] {
        let (s, body) = send(
            &h.app,
            "POST",
            "/v1/notifications",
            &approver,
            Some(json!({
                "channel": "sms", "recipient_ref": recipient,
                "template_key": "advisory_flood", "subject_ref": "alert:1"
            })),
        )
        .await;
        assert_eq!(
            s,
            StatusCode::BAD_REQUEST,
            "contact address {recipient} is refused: {body}"
        );
    }

    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/notifications",
        &approver,
        Some(json!({
            "channel": "sms", "recipient_ref": "device:42",
            "template_key": "advisory_flood", "subject_ref": "alert:1"
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["receipt"], json!("recorded"));
    assert_eq!(body["shadow"]["dispatch"], json!(false));
}

// ---- catalogue search -------------------------------------------------------------------------

#[tokio::test]
async fn catalogue_search_refuses_an_empty_query_and_ranks_exact_code_matches_first() {
    let h = setup().await;
    let (_, viewer) = session_for(&h, &[Role::Viewer]).await;
    let (_, admin) = session_for(&h, &[Role::DomainAdmin]).await;

    let (s, _) = send(
        &h.app,
        "GET",
        "/v1/catalogue/search?q=%20%20",
        &viewer,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "a blank query is refused");
    let (s, _) = send(&h.app, "GET", "/v1/catalogue/search?q=", &viewer, None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "an empty query is refused");

    // Two terms both match "zqN flood". The one whose code carries the words ranks above the one
    // whose label alone carries them.
    let t = format!("zq{}", tag());
    let strong = json!({"code": format!("{t}_flood"), "label": format!("{t} flood level")});
    let weak = json!({"code": format!("{t}_other"), "label": format!("{t} flood water")});
    for term in [&weak, &strong] {
        let (s, body) = send(
            &h.app,
            "POST",
            "/v1/ontology/terms",
            &admin,
            Some(term.clone()),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{body}");
    }

    let (s, body) = send(
        &h.app,
        "GET",
        &format!("/v1/catalogue/search?q={t}%20flood&limit=10"),
        &viewer,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let hits = body["hits"].as_array().expect("hits");
    let pos = |code: &str| hits.iter().position(|h| h["code"] == json!(code));
    let strong_at = pos(&format!("{t}_flood")).expect("strong hit present");
    let weak_at = pos(&format!("{t}_other")).expect("weak hit present");
    assert!(
        strong_at < weak_at,
        "code match ranks above label match: {body}"
    );
}

// ---- publication: recalculation order, and XLSX carried end to end ---------------------------

async fn licensed_source(h: &Harness, registrar: &str, reviewer: &str) -> i64 {
    let (status, source) = send(
        &h.app,
        "POST",
        "/v1/sources",
        registrar,
        Some(json!({
            "code": format!("intake_source_{}", tag()),
            "kind": "file_drop",
            "stale_after_secs": 3600
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{source}");
    let source_id = source["id"].as_i64().unwrap();
    step_up(h, reviewer, "POST /v1/sources/:id/license").await;
    let (status, review) = send(
        &h.app,
        "POST",
        &format!("/v1/sources/{source_id}/license"),
        reviewer,
        Some(json!({
            "dataset_code": "water_level_readings",
            "license_ref": "LIC-TEST",
            "evidence_ref": "https://evidence.test/intake",
            "status": "approved"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{review}");
    source_id
}

async fn publish_csv(
    h: &Harness,
    uploader: &str,
    publisher: &str,
    csv: &str,
    source_id: i64,
) -> (i64, Value) {
    let content = STANDARD.encode(csv);
    let (s, up) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        uploader,
        Some(json!({
            "filename": format!("rec{}.csv", tag()),
            "content_base64": content, "classification": "internal",
            "source_id": source_id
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
            "reason": "verified intake fixture"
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
    (id, published)
}

#[tokio::test]
async fn publish_response_lists_dependent_datasets_in_recalculation_order() {
    let h = setup().await;
    let (_, admin) = session_for(&h, &[Role::DomainAdmin]).await;
    let (_, reviewer) = session_for(&h, &[Role::DomainAdmin]).await;
    let (_, steward_a) = session_for(&h, &[Role::DataSteward]).await;
    let (_, steward_b) = session_for(&h, &[Role::DataSteward]).await;

    let downstream = format!("flood_grid_{}", tag());
    let (s, body) = send(
        &h.app,
        "POST",
        "/v1/datasets/dependencies",
        &admin,
        Some(json!({"upstream": "water_level_readings", "downstream": downstream})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let source_id = licensed_source(&h, &admin, &reviewer).await;

    let csv = format!(
        "unit_code,level_m,observed_on\nRC{},1.2,2024-06-01\n",
        tag()
    );
    let (_, published) = publish_csv(&h, &steward_a, &steward_b, &csv, source_id).await;
    assert_eq!(published["status"], json!("published"));
    let order = published["recalculation_order"].as_array().expect("order");
    assert!(
        order.iter().any(|d| d == &json!(downstream)),
        "the dependent dataset is listed for recalculation: {published}"
    );
}

#[tokio::test]
async fn xlsx_upload_is_published_with_its_date_cells_converted() {
    let h = setup().await;
    let (_, registrar) = session_for(&h, &[Role::DomainAdmin]).await;
    let (_, reviewer) = session_for(&h, &[Role::DomainAdmin]).await;
    let (_, steward_a) = session_for(&h, &[Role::DataSteward]).await;
    let (_, steward_b) = session_for(&h, &[Role::DataSteward]).await;
    let source_id = licensed_source(&h, &registrar, &reviewer).await;
    let unit = format!("XL{}", tag());
    // 45444 is 2024-06-01 in the 1900 date system, in a date-styled cell.
    let file = xlsx_bytes(&["Readings", "Notes"], "45444", &unit);

    let (s, up) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        &steward_a,
        Some(json!({
            "filename": format!("readings{}.xlsx", tag()),
            "content_base64": STANDARD.encode(&file), "classification": "internal",
            "source_id": source_id
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "xlsx upload is accepted: {up}");
    let id = up["id"].as_i64().unwrap();

    // The staged row holds the converted date, not the serial.
    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let staged: String = owner
        .get()
        .await
        .unwrap()
        .query_one(
            "SELECT string_agg(payload::text, ' ') FROM staged_rows WHERE upload_id = $1",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    assert!(
        staged.contains("2024-06-01"),
        "date converted in staging: {staged}"
    );
    assert!(
        !staged.contains("45444"),
        "serial no longer present: {staged}"
    );

    step_up(&h, &steward_b, "POST /v1/uploads/:id/review").await;
    let (review_status, review) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{id}/review"),
        &steward_b,
        Some(json!({
            "decision": "approved",
            "reason": "verified xlsx fixture"
        })),
    )
    .await;
    assert_eq!(review_status, StatusCode::OK, "{review}");
    step_up(&h, &steward_b, "POST /v1/uploads/:id/publish").await;
    let (s, published) = send(
        &h.app,
        "POST",
        &format!("/v1/uploads/{id}/publish"),
        &steward_b,
        Some(json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{published}");
    assert_eq!(published["status"], json!("published"));
    assert_eq!(published["accepted_rows"], json!(1));
}

/// Stage an XLSX upload and return the staged row text, for the date-conversion checks.
async fn stage_xlsx(h: &Harness, steward: &str, file: &[u8]) -> String {
    let (s, up) = send(
        &h.app,
        "POST",
        "/v1/uploads",
        steward,
        Some(json!({
            "filename": format!("readings{}.xlsx", tag()),
            "content_base64": STANDARD.encode(file), "classification": "internal"
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "xlsx upload is accepted: {up}");
    let id = up["id"].as_i64().unwrap();
    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let staged: String = owner
        .get()
        .await
        .unwrap()
        .query_one(
            "SELECT string_agg(payload::text, ' ') FROM staged_rows WHERE upload_id = $1",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    staged
}

#[tokio::test]
async fn xlsx_in_the_1904_date_system_converts_serials_on_the_1904_epoch() {
    let h = setup().await;
    let (_, steward) = session_for(&h, &[Role::DataSteward]).await;
    let unit = format!("XL{}", tag());
    // 43982 is 2024-06-01 in the 1904 date system (it is 45444 in the 1900 system).
    let file = xlsx_bytes_with(&["Readings"], "43982", &unit, true, true);
    let staged = stage_xlsx(&h, &steward, &file).await;
    assert!(
        staged.contains("2024-06-01"),
        "1904 serial converted on the 1904 epoch: {staged}"
    );
    assert!(
        !staged.contains("43982"),
        "serial no longer present: {staged}"
    );
}

#[tokio::test]
async fn xlsx_without_a_styles_part_keeps_numbers_as_written() {
    let h = setup().await;
    let (_, steward) = session_for(&h, &[Role::DataSteward]).await;
    let unit = format!("XL{}", tag());
    // With no styles part no cell is known to be a date, so 45444 stays a number.
    let file = xlsx_bytes_with(&["Readings"], "45444", &unit, false, false);
    let staged = stage_xlsx(&h, &steward, &file).await;
    assert!(staged.contains("45444"), "number kept as written: {staged}");
    assert!(
        !staged.contains("2024-06-01"),
        "no date conversion without styles: {staged}"
    );
}

/// Reply 6, item 6: the ingestion time is stored on the version and shown on publish and on the
/// version read route, separate from the valid period.
#[tokio::test]
async fn known_as_of_is_the_ingestion_time_on_publish_and_on_the_read_route() {
    let h = setup().await;
    let (_, registrar) = session_for(&h, &[Role::DomainAdmin]).await;
    let (_, reviewer) = session_for(&h, &[Role::DomainAdmin]).await;
    let (_, steward_a) = session_for(&h, &[Role::DataSteward]).await;
    let (_, steward_b) = session_for(&h, &[Role::DataSteward]).await;
    let (_, admin) = session_for(&h, &[Role::Admin]).await;
    let source_id = licensed_source(&h, &registrar, &reviewer).await;
    let csv = format!(
        "unit_code,level_m,observed_on\nKA{},1.2,2024-06-01\n",
        tag()
    );
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let (_, published) = publish_csv(&h, &steward_a, &steward_b, &csv, source_id).await;
    let after = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert_eq!(published["status"], json!("published"));
    let known = published["known_as_of_unix"]
        .as_i64()
        .expect("known_as_of_unix");
    assert!(
        (before..=after).contains(&known),
        "the publish response states when the version was taken in: {published}"
    );

    let version_no = published["version_no"].as_i64().unwrap();
    let dataset = published["dataset_code"].as_str().unwrap().to_string();
    let mut req = Request::builder()
        .method("GET")
        .uri(format!(
            "/v1/reports/datasets/{dataset}/versions/{version_no}"
        ))
        .header("authorization", format!("Bearer {admin}"))
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(fresh_addr()));
    let resp = h.app.clone().oneshot(req).await.expect("infallible");
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()["x-known-as-of"],
        known.to_string().as_str(),
        "the read route carries the same ingestion time"
    );
}
