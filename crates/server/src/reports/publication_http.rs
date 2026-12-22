//! PRATIVEDAN publication routes (spec 11.3, 13.2). Creating a publication applies small-cell
//! suppression with the pure domain rule and stores the result. The read routes render the stored
//! record as GeoJSON, XLSX or PDF. Handlers translate only: the rules live in nirapad_domain.

use std::collections::BTreeMap;

use axum::{
    extract::Path,
    http::header,
    response::{IntoResponse, Response},
    Json,
};
use nirapad_domain::export_format::{export_allowed, to_geojson_lines, Caveats, Feature, Prop};
use nirapad_domain::publication::{suppress, Reason};
use nirapad_domain::xlsx::civil_from_unix_days;
use nirapad_domain::{pdf_write, xlsx_write};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::http::{ensure_visible, valid_dataset_code, ReportState};
use super::publication::{NewPublication, PublicationCell, PublicationError, StoredPublication};
use crate::authz::enforce::AuthContext;
use crate::error::ApiError;

/// Printed on every rendering of a publication. Phase 0 never dispatches an export.
pub const SHADOW_BANNER: &str =
    "SHADOW MODE: not dispatched to any recipient. Counts below the threshold are suppressed.";

const DEFAULT_THRESHOLD: u32 = 5;
const MAX_THRESHOLD: u32 = 1000;
const MAX_UNITS: usize = 10_000;

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateBody {
    pub dataset_code: String,
    pub version_no: i32,
    #[serde(default)]
    pub threshold: Option<u32>,
}

fn map_store(e: PublicationError) -> ApiError {
    match e {
        PublicationError::NotFound => ApiError::NotFound,
        PublicationError::Unavailable => ApiError::Unavailable,
        PublicationError::CreatorCannotPublish => ApiError::TwoPersonRequired,
        PublicationError::NotDraft => ApiError::Conflict,
    }
}

/// Exports are written only from a published publication. A draft is not for release.
fn require_published(p: &StoredPublication) -> Result<(), ApiError> {
    if p.published_by.is_some() {
        Ok(())
    } else {
        Err(ApiError::Conflict)
    }
}

fn map_write(e: xlsx_write::WriteError) -> ApiError {
    ApiError::BadRequest(e.to_string())
}

fn reason_label(r: Option<Reason>) -> Option<String> {
    r.map(|r| match r {
        Reason::Primary => "primary".to_string(),
        Reason::Complementary => "complementary".to_string(),
    })
}

/// A publication's summary: the status, the two accounts and the suppression totals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PublicationSummary {
    pub id: i64,
    /// "draft" until a second approver publishes it, then "published".
    pub status: String,
    pub created_by: i64,
    pub published_by: Option<i64>,
    pub dataset_code: String,
    pub version_no: i32,
    pub threshold: u32,
    pub classification: String,
    pub units: usize,
    pub primary_suppressed: usize,
    pub complementary_suppressed: usize,
    pub caveat_lines: Vec<String>,
    pub mode: String,
}

/// One unit's cell in a publication. `value` is null when the count is hidden.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PublicationFeatureView {
    pub unit_code: String,
    pub value: Option<u64>,
    pub reason: Option<String>,
}

/// GET /v1/reports/publications/:id: the summary with every unit's cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PublicationDetail {
    #[serde(flatten)]
    pub summary: PublicationSummary,
    pub features: Vec<PublicationFeatureView>,
}

fn summary_view(p: &StoredPublication) -> PublicationSummary {
    PublicationSummary {
        id: p.id,
        status: p.status().to_string(),
        created_by: p.created_by,
        published_by: p.published_by,
        dataset_code: p.dataset_code.clone(),
        version_no: p.version_no,
        threshold: p.threshold,
        classification: p.classification.clone(),
        units: p.features.len(),
        primary_suppressed: p.primary_suppressed,
        complementary_suppressed: p.complementary_suppressed,
        caveat_lines: p.caveat_lines.clone(),
        mode: "shadow".to_string(),
    }
}

fn summary(p: &StoredPublication) -> Value {
    serde_json::to_value(summary_view(p)).unwrap_or(Value::Null)
}

/// A count as text for the spreadsheet and PDF: the number, or "suppressed" when hidden.
fn shown(value: Option<u64>) -> String {
    value.map_or_else(|| "suppressed".to_string(), |v| v.to_string())
}

/// Loads a publication the caller may see: classification gate, then the scope gate.
async fn load_visible(
    state: &ReportState,
    ctx: &AuthContext,
    id: i64,
) -> Result<StoredPublication, ApiError> {
    let p = state.publications.get(id).await.map_err(map_store)?;
    if !export_allowed(&p.classification) {
        return Err(ApiError::Forbidden);
    }
    ensure_visible(&*state.geo, ctx, p.coverage_unit_id).await?;
    Ok(p)
}

/// POST /v1/reports/publications: suppresses a published version's unit counts and stores the result.
pub async fn create(
    axum::Extension(state): axum::Extension<ReportState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Json(body): Json<CreateBody>,
) -> Result<Json<Value>, ApiError> {
    if !valid_dataset_code(&body.dataset_code) {
        return Err(ApiError::BadRequest("invalid dataset code".into()));
    }
    if body.version_no < 1 {
        return Err(ApiError::BadRequest("invalid version".into()));
    }
    let threshold = body.threshold.unwrap_or(DEFAULT_THRESHOLD);
    if threshold > MAX_THRESHOLD {
        return Err(ApiError::BadRequest(format!(
            "threshold must be at most {MAX_THRESHOLD}"
        )));
    }
    let version = state
        .source
        .published_version(&body.dataset_code, body.version_no)
        .await
        .map_err(|e| match e {
            super::http::ReportSourceError::NotFound => ApiError::NotFound,
            super::http::ReportSourceError::Unavailable => ApiError::Unavailable,
        })?;
    if !export_allowed(&version.meta.classification) {
        return Err(ApiError::Forbidden);
    }
    ensure_visible(&*state.geo, &ctx, version.coverage_unit_id).await?;
    state
        .killswitch
        .guard(
            "prativedan",
            Some(&body.dataset_code),
            version.coverage_unit_id,
        )
        .await
        .map_err(crate::killswitch::pg::PgKillSwitchStore::guard_refusal)?;

    let unit_col = version
        .rows
        .first()
        .and_then(|header| header.iter().position(|c| c == "unit_code"))
        .ok_or_else(|| ApiError::BadRequest("dataset has no unit_code column".into()))?;
    // Rows are counted per unit in code order, so the result does not depend on upload order.
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut total: u64 = 0;
    for row in version.rows.iter().skip(1) {
        let unit = row.get(unit_col).cloned().unwrap_or_default();
        *counts.entry(unit).or_insert(0) += 1;
        total += 1;
    }
    if counts.len() > MAX_UNITS {
        return Err(ApiError::BadRequest(format!(
            "a publication covers at most {MAX_UNITS} units"
        )));
    }
    let pairs: Vec<(String, u64)> = counts.into_iter().collect();
    let outcome =
        suppress(&pairs, u64::from(threshold), Some(total)).map_err(|_| ApiError::Internal)?;

    let day = state.clock.now_unix() / 86_400;
    let (y, m, d) = civil_from_unix_days(day);
    let caveats = Caveats {
        classification: version.meta.classification.clone(),
        report_date: format!("{y:04}-{m:02}-{d:02}"),
        geography: version.meta.coverage_note.clone(),
        reporting_period: "not stated".to_string(),
        source_versions: vec![format!("{} v{}", body.dataset_code, body.version_no)],
        methodology: format!(
            "small-cell suppression, threshold {threshold}; complementary suppression when a total is published"
        ),
        quality: "rows validated at publish".to_string(),
        coverage: outcome.published_total.map_or_else(
            || format!("{} units, total withheld", outcome.cells.len()),
            |published_total| format!("{} units, {published_total} rows", outcome.cells.len()),
        ),
    }
    .lines();
    let mut caveat_lines = caveats;
    caveat_lines.push(format!("source SHA-256: {}", version.source_sha256));
    let cells = outcome
        .cells
        .iter()
        .map(|c| PublicationCell {
            unit_code: c.name.clone(),
            value: c.value,
            reason: reason_label(c.reason),
        })
        .collect();
    let stored = state
        .publications
        .create(NewPublication {
            dataset_code: body.dataset_code,
            version_no: body.version_no,
            threshold,
            classification: version.meta.classification.clone(),
            coverage_unit_id: version.coverage_unit_id,
            primary_suppressed: outcome.primary,
            complementary_suppressed: outcome.complementary,
            caveat_lines,
            cells,
            created_by: ctx.account_id,
        })
        .await
        .map_err(map_store)?;
    Ok(Json(summary(&stored)))
}

/// POST /v1/reports/publications/:id/publish: a second approver publishes a draft. The approver
/// must be a different account from the creator (refused with two_person_required), and the
/// route requires a fresh step-up. Repeating a publish is refused with conflict.
pub async fn publish(
    axum::Extension(state): axum::Extension<ReportState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let p = load_visible(&state, &ctx, id).await?;
    state
        .killswitch
        .guard("prativedan", Some(&p.dataset_code), p.coverage_unit_id)
        .await
        .map_err(crate::killswitch::pg::PgKillSwitchStore::guard_refusal)?;
    let stored = state
        .publications
        .publish(id, ctx.account_id)
        .await
        .map_err(map_store)?;
    Ok(Json(summary(&stored)))
}

/// GET /v1/reports/publications/:id
pub async fn get(
    axum::Extension(state): axum::Extension<ReportState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<PublicationDetail>, ApiError> {
    let p = load_visible(&state, &ctx, id).await?;
    Ok(Json(PublicationDetail {
        summary: summary_view(&p),
        features: p
            .features
            .iter()
            .map(|f| PublicationFeatureView {
                unit_code: f.unit_code.clone(),
                value: f.value,
                reason: f.reason.clone(),
            })
            .collect(),
    }))
}

/// GET /v1/reports/publications/:id/geojson: RFC 7946 FeatureCollection, WGS 84, longitude first.
pub async fn geojson(
    axum::Extension(state): axum::Extension<ReportState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    let p = load_visible(&state, &ctx, id).await?;
    require_published(&p)?;
    let features: Vec<Feature> = p
        .features
        .iter()
        .map(|f| Feature {
            properties: vec![
                ("unit_code".to_string(), Prop::Text(f.unit_code.clone())),
                (
                    "count".to_string(),
                    f.value.map_or(Prop::Hidden, Prop::Count),
                ),
                ("suppressed".to_string(), Prop::Flag(f.value.is_none())),
            ],
            geometry_json: f.geometry.clone().unwrap_or_else(|| "null".to_string()),
        })
        .collect();
    let body = to_geojson_lines(&p.caveat_lines, &features);
    Ok(([(header::CONTENT_TYPE, "application/geo+json")], body).into_response())
}

/// GET /v1/reports/publications/:id/xlsx: one sheet with the banner, the caveats and the counts.
pub async fn xlsx(
    axum::Extension(state): axum::Extension<ReportState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    let p = load_visible(&state, &ctx, id).await?;
    require_published(&p)?;
    let rows: Vec<Vec<String>> = p
        .features
        .iter()
        .map(|f| vec![f.unit_code.clone(), shown(f.value)])
        .collect();
    let bytes = xlsx_write::caveat_xlsx(
        SHADOW_BANNER,
        &p.caveat_lines,
        &["unit_code", "count"],
        &rows,
    )
    .map_err(map_write)?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"publication-{}.xlsx\"", p.id),
            ),
        ],
        bytes,
    )
        .into_response())
}

/// GET /v1/reports/publications/:id/pdf: the banner, the caveat block, then one line per unit.
pub async fn pdf(
    axum::Extension(state): axum::Extension<ReportState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    let p = load_visible(&state, &ctx, id).await?;
    require_published(&p)?;
    let mut lines: Vec<String> = vec![SHADOW_BANNER.to_string()];
    lines.extend(p.caveat_lines.iter().cloned());
    lines.push(String::new());
    lines.extend(
        p.features
            .iter()
            .map(|f| format!("{}: {}", f.unit_code, shown(f.value))),
    );
    let bytes = pdf_write::caveat_pdf(&lines).map_err(map_write)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/pdf".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"publication-{}.pdf\"", p.id),
            ),
        ],
        bytes,
    )
        .into_response())
}
