use axum::{extract::Path, Json};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::authz::enforce::AuthContext;
use crate::authz::rbac::Role;
use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::ingest::inspect::inspect_bytes;
use crate::ingest::publish::{publish_version, PublishError, PublishVersionRequest};
use crate::ingest::stage::{stage_csv, StageError};
use crate::ingest::store::{
    ArchivedUpload, IngestStore, IngestStoreError, IntakeSpec, StagedUpload, StagingSummary,
    UploadStatus,
};
use nirapad_domain::classification::DataClass;
use nirapad_domain::formats::{self, Format, FormatReport};
use nirapad_domain::geopackage;
use nirapad_domain::temporal::{local_to_utc, valid_window, ValidWindow};
use sha2::{Digest, Sha256};

#[derive(Clone)]
pub struct IngestState {
    pub store: Arc<dyn IngestStore>,
    /// Kill switch: an engaged stop refuses publication (component "udbhav").
    pub killswitch: Arc<crate::killswitch::pg::PgKillSwitchStore>,
}

/// The uploader is the session's account. No uploader id is read from the request.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct UploadRequest {
    pub filename: String,
    /// Base64-encoded file content for demo; production uses multipart.
    pub content_base64: String,
    /// Registered acquisition source; required before a staged upload can be published.
    #[serde(default)]
    pub source_id: Option<i64>,
    #[serde(default = "default_class")]
    pub classification: String,
    /// The dataset whose schema the rows are validated against.
    #[serde(default = "default_dataset")]
    pub dataset_code: String,
}

fn default_class() -> String {
    "internal".into()
}

fn default_dataset() -> String {
    "water_level_readings".into()
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PublishBody {
    #[serde(default = "default_dataset")]
    pub dataset_code: String,
    #[serde(default)]
    pub coverage_unit_id: Option<i64>,
    /// Start of the valid period, as wall-clock seconds in `zone`. Given with `zone`.
    #[serde(default)]
    pub valid_from_local: Option<i64>,
    /// End of the valid period (exclusive), wall-clock seconds in `zone`. Optional.
    #[serde(default)]
    pub valid_to_local: Option<i64>,
    #[serde(default)]
    pub zone: Option<String>,
}

/// Convert the publisher's wall-clock window to UTC. A window needs its zone, and a zone needs a
/// window; anything else is refused rather than guessed.
fn window_from_body(body: &PublishBody) -> Result<(Option<ValidWindow>, Option<String>), ApiError> {
    match (
        body.valid_from_local,
        body.zone.as_deref(),
        body.valid_to_local,
    ) {
        (None, None, None) => Ok((None, None)),
        (Some(from), Some(zone), to) => {
            let from_utc = local_to_utc(from, zone).map_err(|_| {
                ApiError::BadRequest("zone is not a known fixed-offset zone".into())
            })?;
            let to_utc = match to {
                Some(t) => Some(
                    local_to_utc(t, zone)
                        .map_err(|_| ApiError::BadRequest("zone is not known".into()))?,
                ),
                None => None,
            };
            let window =
                valid_window(from_utc, to_utc).map_err(|e| ApiError::BadRequest(e.to_string()))?;
            Ok((Some(window), Some(zone.to_string())))
        }
        _ => Err(ApiError::BadRequest(
            "valid_from_local and zone must be given together".into(),
        )),
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct PublishResponse {
    pub status: &'static str,
    pub dataset_code: String,
    pub version_no: i32,
    pub schema_version: i32,
    pub source_id: Option<i64>,
    pub license_review_id: Option<i64>,
    pub accepted_rows: usize,
    /// Datasets to recalculate after this version, in dependency order.
    pub recalculation_order: Vec<String>,
    pub valid_from_utc: Option<i64>,
    pub valid_to_utc: Option<i64>,
    pub zone: Option<String>,
    /// When the system took this version in (unix seconds). Separate from the valid period.
    pub known_as_of_unix: i64,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UploadResponse {
    pub id: i64,
    pub source_id: Option<i64>,
    pub status: String,
    pub row_count: usize,
    pub accepted_rows: usize,
    pub rejected_rows: usize,
    pub sha256: String,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct UploadReviewBody {
    /// `approved` or `rejected`
    pub decision: String,
    pub reason: String,
}

pub async fn review_upload(
    axum::Extension(state): axum::Extension<IngestState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<UploadReviewBody>,
) -> Result<Json<crate::ingest::store::UploadReviewDecision>, ApiError> {
    let decision = body.decision.trim();
    let reason = body.reason.trim();
    if !matches!(decision, "approved" | "rejected") || !(3..=1000).contains(&reason.chars().count())
    {
        return Err(ApiError::BadRequest(
            "decision must be approved or rejected with a 3 to 1000 character reason".into(),
        ));
    }
    state
        .store
        .record_upload_review(id, ctx.account_id, decision, reason, now_secs())
        .await
        .map(Json)
        .map_err(|error| match error {
            IngestStoreError::NotFound => ApiError::NotFound,
            IngestStoreError::Conflict => ApiError::Conflict,
            _ => ApiError::Unavailable,
        })
}

pub async fn upload_reviews(
    axum::Extension(state): axum::Extension<IngestState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<crate::ingest::store::UploadReviewDecision>>, ApiError> {
    state
        .store
        .upload_reviews(id)
        .await
        .map(Json)
        .map_err(|error| match error {
            IngestStoreError::NotFound => ApiError::NotFound,
            _ => ApiError::Unavailable,
        })
}

fn upload_response(
    upload: &StagedUpload,
    accepted_rows: usize,
    rejected_rows: usize,
) -> UploadResponse {
    UploadResponse {
        id: upload.id,
        source_id: upload.source_id,
        status: match upload.status {
            UploadStatus::Staged => "staged",
            UploadStatus::Validated => "validated",
            UploadStatus::Published => "published",
            UploadStatus::Rejected => "rejected",
        }
        .into(),
        row_count: upload.row_count,
        accepted_rows,
        rejected_rows,
        sha256: upload.content_sha256.clone(),
        shadow: shadow_banner(),
    }
}

fn data_class_from_name(name: &str) -> Result<DataClass, ApiError> {
    match name {
        "public" => Ok(DataClass::Public),
        "internal" => Ok(DataClass::Internal),
        "restricted" => Ok(DataClass::Restricted),
        "sensitive" => Ok(DataClass::Sensitive),
        _ => Err(ApiError::BadRequest("invalid classification".into())),
    }
}

fn upload_metadata_matches(existing: &StagedUpload, requested: &StagedUpload) -> bool {
    existing.uploader_id == requested.uploader_id
        && existing.source_id == requested.source_id
        && existing.filename == requested.filename
        && existing.content_sha256 == requested.content_sha256
        && existing.byte_size == requested.byte_size
        && existing.classification == requested.classification
        && existing.row_count == requested.row_count
}

fn parser_version_for_data(data: &[u8]) -> &'static str {
    if crate::ingest::jsonl::looks_like_jsonl(data) {
        "jsonl-v1"
    } else if crate::ingest::geojson::looks_like_geojson(data) {
        "geojson-v1"
    } else if matches!(formats::detect(data), Ok(Format::Xlsx)) {
        "xlsx-first-sheet-v1"
    } else {
        "csv-v1"
    }
}

async fn resume_existing_upload(
    state: &IngestState,
    uploader_id: i64,
    source_id: Option<i64>,
    filename: &str,
    checksum: &str,
    byte_size: usize,
    classification: DataClass,
    dataset_code: &str,
    schema_version: i32,
    parser_version: &str,
) -> Result<Option<UploadResponse>, ApiError> {
    let existing = match state.store.get_upload_by_checksum(checksum).await {
        Ok(upload) => upload,
        Err(IngestStoreError::NotFound) => return Ok(None),
        Err(_) => return Err(ApiError::Unavailable),
    };
    if existing.uploader_id != uploader_id
        || existing.source_id != source_id
        || existing.filename != filename
        || existing.byte_size != byte_size
        || existing.classification != classification
        || !matches!(
            existing.status,
            UploadStatus::Staged | UploadStatus::Validated
        )
    {
        return Err(ApiError::Conflict);
    }
    if let Some(spec) = state
        .store
        .intake_spec(existing.id)
        .await
        .map_err(|_| ApiError::Unavailable)?
    {
        if spec.dataset_code != dataset_code
            || spec.schema_version != schema_version
            || spec.parser_version != parser_version
        {
            return Err(ApiError::Conflict);
        }
    }
    let Some(summary) = state
        .store
        .staging_summary(existing.id)
        .await
        .map_err(|_| ApiError::Unavailable)?
    else {
        return Ok(None);
    };
    if summary.dataset_code != dataset_code || summary.schema_version != schema_version {
        return Err(ApiError::Conflict);
    }
    Ok(Some(upload_response(
        &existing,
        summary.accepted_rows,
        summary.rejected_rows,
    )))
}

async fn create_or_resume_upload(
    state: &IngestState,
    requested: StagedUpload,
    dataset_code: &str,
    schema_version: i32,
    parser_version: &str,
    raw_bytes: &[u8],
) -> Result<(StagedUpload, Option<StagingSummary>), ApiError> {
    let spec = IntakeSpec {
        dataset_code: dataset_code.to_string(),
        schema_version,
        parser_version: parser_version.to_string(),
        raw_bytes: raw_bytes.to_vec(),
    };
    match state
        .store
        .create_upload_for_intake(requested.clone(), spec.clone())
        .await
    {
        Ok(upload) => Ok((upload, None)),
        Err(IngestStoreError::DuplicateChecksum) => {
            let existing = state
                .store
                .get_upload_by_checksum(&requested.content_sha256)
                .await
                .map_err(|_| ApiError::Unavailable)?;
            if !upload_metadata_matches(&existing, &requested)
                || !matches!(
                    existing.status,
                    UploadStatus::Staged | UploadStatus::Validated
                )
            {
                return Err(ApiError::Conflict);
            }
            let saved_spec = state
                .store
                .intake_spec(existing.id)
                .await
                .map_err(|_| ApiError::Unavailable)?;
            let summary = state
                .store
                .staging_summary(existing.id)
                .await
                .map_err(|_| ApiError::Unavailable)?;
            if saved_spec.as_ref().is_some_and(|saved| saved != &spec)
                || (saved_spec.is_none() && summary.is_none())
            {
                return Err(ApiError::Conflict);
            }
            if summary
                .as_ref()
                .is_some_and(|saved| {
                    saved.dataset_code != dataset_code || saved.schema_version != schema_version
                })
            {
                return Err(ApiError::Conflict);
            }
            Ok((existing, summary))
        }
        Err(IngestStoreError::Unavailable) => Err(ApiError::Unavailable),
        Err(IngestStoreError::NotFound) => Err(ApiError::NotFound),
        Err(IngestStoreError::Conflict) => Err(ApiError::Conflict),
    }
}

#[derive(Debug, Serialize)]
pub struct QuarantineRow {
    pub row_no: i32,
    pub payload: serde_json::Value,
    pub reasons: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct QuarantineResponse {
    pub upload_id: i64,
    pub rows: Vec<QuarantineRow>,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ActiveVersionRequest {
    /// `withdraw` clears the active pointer; `rollback` points to an earlier version.
    pub action: String,
    pub version_no: Option<i32>,
    pub reason: String,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ActiveVersionResponse {
    pub dataset_code: String,
    pub version_no: Option<i32>,
    pub status: &'static str,
    pub shadow: serde_json::Value,
}

pub async fn quarantine(
    axum::Extension(state): axum::Extension<IngestState>,
    Path(id): Path<i64>,
) -> Result<Json<QuarantineResponse>, ApiError> {
    let rows = state
        .store
        .quarantined_rows(id)
        .await
        .map_err(|error| match error {
            IngestStoreError::NotFound => ApiError::NotFound,
            _ => ApiError::Unavailable,
        })?;
    Ok(Json(QuarantineResponse {
        upload_id: id,
        rows: rows
            .into_iter()
            .map(|row| QuarantineRow {
                row_no: row.row_no,
                payload: row.payload,
                reasons: row.reasons,
            })
            .collect(),
        shadow: shadow_banner(),
    }))
}

pub async fn dataset_schema(
    axum::Extension(state): axum::Extension<IngestState>,
    Path(code): Path<String>,
) -> Result<Json<crate::ingest::store::DatasetSchema>, ApiError> {
    state
        .store
        .schema(&code)
        .await
        .map_err(|_| ApiError::Unavailable)?
        .map(Json)
        .ok_or(ApiError::NotFound)
}

pub async fn active_version(
    axum::Extension(state): axum::Extension<IngestState>,
    Path(code): Path<String>,
) -> Result<Json<ActiveVersionResponse>, ApiError> {
    let version_no = state
        .store
        .active_version(&code)
        .await
        .map_err(|error| match error {
            IngestStoreError::NotFound => ApiError::NotFound,
            _ => ApiError::Unavailable,
        })?;
    Ok(Json(ActiveVersionResponse {
        dataset_code: code,
        version_no,
        status: if version_no.is_some() {
            "active"
        } else {
            "withdrawn"
        },
        shadow: shadow_banner(),
    }))
}

pub async fn set_active_version(
    axum::Extension(state): axum::Extension<IngestState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Path(code): Path<String>,
    Json(body): Json<ActiveVersionRequest>,
) -> Result<Json<ActiveVersionResponse>, ApiError> {
    let reason = body.reason.trim();
    let valid_command = match body.action.as_str() {
        "withdraw" => body.version_no.is_none(),
        "rollback" => body.version_no.is_some_and(|version| version > 0),
        _ => false,
    };
    if !(3..=1000).contains(&reason.chars().count()) || !valid_command {
        return Err(ApiError::BadRequest(
            "action must be withdraw or rollback with a positive version, plus a 3 to 1000 character reason".into(),
        ));
    }
    let version_no = state
        .store
        .set_active_version(&code, body.version_no, ctx.account_id, reason)
        .await
        .map_err(|error| match error {
            IngestStoreError::NotFound => ApiError::NotFound,
            IngestStoreError::Conflict => ApiError::Conflict,
            _ => ApiError::Unavailable,
        })?;
    Ok(Json(ActiveVersionResponse {
        dataset_code: code,
        version_no,
        status: if version_no.is_some() {
            "active"
        } else {
            "withdrawn"
        },
        shadow: shadow_banner(),
    }))
}

pub async fn lineage(
    axum::Extension(state): axum::Extension<IngestState>,
    axum::extract::Path((code, version_no)): axum::extract::Path<(String, i32)>,
) -> Result<Json<crate::ingest::store::DatasetLineage>, ApiError> {
    state
        .store
        .lineage(&code, version_no)
        .await
        .map_err(|_| ApiError::Unavailable)?
        .map(Json)
        .ok_or(ApiError::NotFound)
}

pub async fn create_upload(
    axum::Extension(state): axum::Extension<IngestState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Json(body): Json<UploadRequest>,
) -> Result<Json<UploadResponse>, ApiError> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let data = STANDARD
        .decode(&body.content_base64)
        .map_err(|_| ApiError::BadRequest("invalid base64".into()))?;
    let classification = data_class_from_name(&body.classification)?;
    let schema_version = crate::ingest::schema::version_for(&body.dataset_code)
        .ok_or_else(|| ApiError::BadRequest("unknown dataset".into()))?;
    let parser_version = parser_version_for_data(&data);
    let checksum = hex::encode(Sha256::digest(&data));
    if let Some(response) = resume_existing_upload(
        &state,
        ctx.account_id,
        body.source_id,
        &body.filename,
        &checksum,
        data.len(),
        classification,
        &body.dataset_code,
        schema_version,
        parser_version,
    )
    .await?
    {
        return Ok(Json(response));
    }
    if crate::ingest::jsonl::looks_like_jsonl(&data) {
        return create_jsonl_upload(&state, &ctx, &body, &data).await;
    }
    if crate::ingest::geojson::looks_like_geojson(&data) {
        return create_geojson_upload(&state, &ctx, &body, &data).await;
    }
    // Row data arrives as CSV text or as XLSX (converted to CSV, first sheet). Other binary
    // formats are metadata only and are read through POST /v1/ingest/inspect.
    let format = formats::detect(&data).map_err(|e| ApiError::Unprocessable(e.to_string()))?;
    let converted: Vec<u8>;
    let payload: &[u8] = match format {
        Format::Xlsx => {
            converted = crate::ingest::xlsx::first_sheet_csv(&data)
                .map_err(|e| ApiError::Unprocessable(e.to_string()))?;
            &converted
        }
        Format::Unknown => &data,
        other => {
            return Err(ApiError::Unprocessable(format!(
                "{} is not row data; use POST /v1/ingest/inspect for its metadata",
                format_label(other)
            )))
        }
    };
    let mut report = inspect_bytes(payload).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    // The checksum and size describe the file as uploaded, not the CSV it was converted to.
    report.sha256_hex = hex::encode(Sha256::digest(&data));
    report.byte_size = data.len();
    let specs = crate::ingest::schema::spec_for(&body.dataset_code)
        .ok_or_else(|| ApiError::BadRequest("unknown dataset".into()))?;
    let schema_version = crate::ingest::schema::version_for(&body.dataset_code)
        .ok_or_else(|| ApiError::BadRequest("unknown dataset".into()))?;
    let text = std::str::from_utf8(payload).map_err(|_| ApiError::BadRequest("not utf8".into()))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let dataset_code = body.dataset_code.clone();
    let class = classification;
    let upload = StagedUpload {
        id: 0,
        uploader_id: ctx.account_id,
        source_id: body.source_id,
        filename: body.filename,
        content_sha256: report.sha256_hex.clone(),
        byte_size: report.byte_size,
        status: UploadStatus::Staged,
        classification: class,
        row_count: report.row_count,
    };
    let parser_version = parser_version_for_data(&data);
    let (created, resumed) = create_or_resume_upload(
        &state,
        upload,
        &dataset_code,
        schema_version,
        parser_version,
        &data,
    )
    .await?;
    if let Some(summary) = resumed {
        return Ok(Json(upload_response(
            &created,
            summary.accepted_rows,
            summary.rejected_rows,
        )));
    }
    let summary = stage_csv(
        &*state.store,
        created.id,
        &dataset_code,
        schema_version,
        text,
        &specs,
    )
    .await
    .map_err(|e| match e {
        StageError::Csv(_) | StageError::NoHeader => ApiError::Unprocessable("invalid csv".into()),
        StageError::Store(_) => ApiError::Unavailable,
    })?;
    Ok(Json(upload_response(
        &created,
        summary.accepted,
        summary.rejected,
    )))
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The publisher is the session's account. Publication creates the next dataset version.
pub async fn publish_upload(
    axum::Extension(state): axum::Extension<IngestState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<PublishBody>,
) -> Result<Json<PublishResponse>, ApiError> {
    if crate::ingest::schema::spec_for(&body.dataset_code).is_none() {
        return Err(ApiError::BadRequest("unknown dataset".into()));
    }
    state
        .killswitch
        .guard("udbhav", Some(&body.dataset_code), body.coverage_unit_id)
        .await
        .map_err(crate::killswitch::pg::PgKillSwitchStore::guard_refusal)?;
    let upload = state
        .store
        .get_upload(id)
        .await
        .map_err(|error| match error {
            IngestStoreError::NotFound => ApiError::NotFound,
            _ => ApiError::Unavailable,
        })?;
    if upload.uploader_id == ctx.account_id {
        return Err(ApiError::Forbidden);
    }
    if !state
        .store
        .has_approved_upload_review(id)
        .await
        .map_err(|_| ApiError::Unavailable)?
    {
        return Err(ApiError::Unprocessable(
            "an upload must have a current steward approval before publication".into(),
        ));
    }
    if upload.source_id.is_none()
        || !state
            .store
            .source_license_allows(id, &body.dataset_code)
            .await
            .map_err(|_| ApiError::Unavailable)?
    {
        return Err(ApiError::Unprocessable(
            "an independently reviewed, currently approved source license is required".into(),
        ));
    }
    let (valid, zone) = window_from_body(&body)?;
    let published = publish_version(
        &*state.store,
        PublishVersionRequest {
            upload_id: id,
            publisher_id: ctx.account_id,
            is_data_steward: ctx.roles.contains(&Role::DataSteward),
            dataset_code: body.dataset_code,
            coverage_unit_id: body.coverage_unit_id,
            now_unix: now_secs(),
            valid,
            zone: zone.clone(),
        },
    )
    .await
    .map_err(|e| match e {
        PublishError::NotFound => ApiError::NotFound,
        PublishError::UploaderExcluded => ApiError::Forbidden,
        PublishError::ReviewRequired => ApiError::Unprocessable(
            "an upload must have a current steward approval before publication".into(),
        ),
        PublishError::ClassificationRefused => ApiError::Forbidden,
        PublishError::RoleRequired => ApiError::Forbidden,
        PublishError::NoRows => ApiError::BadRequest("no rows".into()),
        PublishError::NotStaged => ApiError::Conflict,
        PublishError::QualityBlocked => ApiError::Unprocessable(
            "quality below threshold: a second approver must record an exception".into(),
        ),
        PublishError::UnknownDataset => ApiError::BadRequest("unknown dataset".into()),
        PublishError::DependencyCycle => {
            ApiError::Unprocessable("dependency graph contains a cycle".into())
        }
        PublishError::Unavailable => ApiError::Unavailable,
    })?;
    let record = published.record;
    Ok(Json(PublishResponse {
        status: "published",
        dataset_code: record.dataset_code,
        version_no: record.version_no,
        schema_version: record.schema_version,
        source_id: record.source_id,
        license_review_id: record.license_review_id,
        accepted_rows: record.accepted_rows,
        recalculation_order: published.recalculation_order,
        valid_from_utc: valid.map(|w| w.from_utc),
        valid_to_utc: valid.and_then(|w| w.to_utc),
        zone,
        known_as_of_unix: record.known_as_of,
        shadow: shadow_banner(),
    }))
}

#[derive(Debug, Deserialize)]
pub struct QualityExceptionBody {
    pub reason: String,
}

/// A data steward other than the uploader records an exception against the latest blocking
/// quality report. Publication still needs the next attempt to be made by a steward.
pub async fn record_quality_exception(
    axum::Extension(state): axum::Extension<IngestState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<QualityExceptionBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !ctx.roles.contains(&Role::DataSteward) {
        return Err(ApiError::Forbidden);
    }
    let reason = body.reason.trim();
    if reason.is_empty() || reason.chars().count() > 1000 {
        return Err(ApiError::BadRequest(
            "reason must be 1 to 1000 characters".into(),
        ));
    }
    let upload = state.store.get_upload(id).await.map_err(|e| match e {
        IngestStoreError::NotFound => ApiError::NotFound,
        _ => ApiError::Unavailable,
    })?;
    if upload.uploader_id == ctx.account_id {
        return Err(ApiError::Forbidden);
    }
    let threshold = nirapad_domain::subsystems::gunavatta::QualityThresholds::default().min_score;
    state
        .store
        .record_quality_exception(id, ctx.account_id, reason, threshold)
        .await
        .map_err(|e| match e {
            IngestStoreError::NotFound => ApiError::NotFound,
            IngestStoreError::Conflict => ApiError::Conflict,
            _ => ApiError::Unavailable,
        })?;
    Ok(Json(serde_json::json!({
        "upload_id": id,
        "status": "exception_recorded",
        "shadow": shadow_banner(),
    })))
}

/// Stages a GeoJSON boundary file. The content decides the format; the dataset must be the
/// boundary dataset. Rejected features are kept with their reasons and never published.
async fn create_geojson_upload(
    state: &IngestState,
    ctx: &AuthContext,
    body: &UploadRequest,
    data: &[u8],
) -> Result<Json<UploadResponse>, ApiError> {
    use crate::ingest::geojson::{parse_boundaries, GEO_DATASET};
    use sha2::{Digest, Sha256};

    if body.dataset_code != GEO_DATASET {
        return Err(ApiError::BadRequest(
            "GeoJSON files are accepted only for the geo_boundaries dataset".into(),
        ));
    }
    if data.len() > 5 * 1024 * 1024 {
        return Err(ApiError::BadRequest("file too large".into()));
    }
    if data.contains(&0) {
        return Err(ApiError::BadRequest("contains NUL byte".into()));
    }
    let text = std::str::from_utf8(data).map_err(|_| ApiError::BadRequest("not utf8".into()))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let parsed = parse_boundaries(text).map_err(|e| ApiError::Unprocessable(e.to_string()))?;
    let class = data_class_from_name(&body.classification)?;
    let sha256 = hex::encode(Sha256::digest(data));
    let accepted_rows = parsed.accepted.len();
    let rejected_rows = parsed.rejected.len();
    let row_count = accepted_rows + rejected_rows;
    let schema_version = crate::ingest::schema::version_for(GEO_DATASET)
        .ok_or_else(|| ApiError::BadRequest("unknown dataset".into()))?;
    let (created, resumed) = create_or_resume_upload(
        state,
        StagedUpload {
            id: 0,
            uploader_id: ctx.account_id,
            source_id: body.source_id,
            filename: body.filename.clone(),
            content_sha256: sha256.clone(),
            byte_size: data.len(),
            status: UploadStatus::Staged,
            classification: class,
            row_count,
        },
        GEO_DATASET,
        schema_version,
        "geojson-v1",
        data,
    )
    .await?;
    if let Some(summary) = resumed {
        return Ok(Json(upload_response(
            &created,
            summary.accepted_rows,
            summary.rejected_rows,
        )));
    }
    state
        .store
        .stage_batch(
            created.id,
            GEO_DATASET,
            schema_version,
            parsed.accepted,
            parsed.rejected,
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(upload_response(
        &created,
        accepted_rows,
        rejected_rows,
    )))
}

/// Stages a JSON-lines file for the dataset named in the request. Every line is checked against
/// the dataset's required columns; rejected lines are kept with their reasons.
async fn create_jsonl_upload(
    state: &IngestState,
    ctx: &AuthContext,
    body: &UploadRequest,
    data: &[u8],
) -> Result<Json<UploadResponse>, ApiError> {
    use crate::ingest::jsonl::{parse_lines, JsonlError};
    use sha2::{Digest, Sha256};

    let specs = crate::ingest::schema::spec_for(&body.dataset_code)
        .ok_or_else(|| ApiError::BadRequest("unknown dataset".into()))?;
    let schema_version = crate::ingest::schema::version_for(&body.dataset_code)
        .ok_or_else(|| ApiError::BadRequest("unknown dataset".into()))?;
    if data.len() > 5 * 1024 * 1024 {
        return Err(ApiError::BadRequest("file too large".into()));
    }
    if data.contains(&0) {
        return Err(ApiError::BadRequest("contains NUL byte".into()));
    }
    let text = std::str::from_utf8(data).map_err(|_| ApiError::BadRequest("not utf8".into()))?;
    let parsed = parse_lines(text, &specs).map_err(|e| match e {
        JsonlError::Empty | JsonlError::TooMany => ApiError::Unprocessable(e.to_string()),
    })?;
    let class = data_class_from_name(&body.classification)?;
    let sha256 = hex::encode(Sha256::digest(data));
    let accepted_rows = parsed.accepted.len();
    let rejected_rows = parsed.rejected.len();
    let row_count = accepted_rows + rejected_rows;
    let (created, resumed) = create_or_resume_upload(
        state,
        StagedUpload {
            id: 0,
            uploader_id: ctx.account_id,
            source_id: body.source_id,
            filename: body.filename.clone(),
            content_sha256: sha256.clone(),
            byte_size: data.len(),
            status: UploadStatus::Staged,
            classification: class,
            row_count,
        },
        &body.dataset_code,
        schema_version,
        "jsonl-v1",
        data,
    )
    .await?;
    if let Some(summary) = resumed {
        return Ok(Json(upload_response(
            &created,
            summary.accepted_rows,
            summary.rejected_rows,
        )));
    }
    state
        .store
        .stage_batch(
            created.id,
            &body.dataset_code,
            schema_version,
            parsed.accepted,
            parsed.rejected,
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(upload_response(
        &created,
        accepted_rows,
        rejected_rows,
    )))
}

/// Largest accepted base64 body for metadata inspection (about 32 MB decoded).
const MAX_INSPECT_B64: usize = 44 * 1024 * 1024;

#[derive(Debug, Deserialize)]
pub struct InspectBody {
    pub content_base64: String,
}

fn format_label(f: Format) -> &'static str {
    match f {
        Format::Zip => "zip archive",
        Format::Shapefile => "shapefile",
        Format::GeoPackage => "geopackage",
        Format::GeoTiff => "geotiff",
        Format::NetCdfClassic | Format::NetCdf4 => "netcdf",
        Format::Xlsx => "xlsx",
        Format::Unknown => "file",
    }
}

/// Metadata for a binary file, without staging anything: sheet names, shapefile record counts,
/// GeoPackage and GeoTIFF headers, NetCDF dimensions and variables.
pub async fn inspect_format(
    Json(body): Json<InspectBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    if body.content_base64.len() > MAX_INSPECT_B64 {
        return Err(ApiError::BadRequest("file is too large".into()));
    }
    let data = STANDARD
        .decode(&body.content_base64)
        .map_err(|_| ApiError::BadRequest("invalid base64".into()))?;
    let report = formats::inspect(&data).map_err(|e| ApiError::Unprocessable(e.to_string()))?;
    let metadata = match report {
        FormatReport::Xlsx => {
            let sheets = crate::ingest::xlsx::sheet_names(&data)
                .map_err(|e| ApiError::Unprocessable(e.to_string()))?;
            serde_json::json!({ "format": "xlsx", "sheets": sheets })
        }
        FormatReport::Zip { entries } => serde_json::json!({ "format": "zip", "entries": entries }),
        FormatReport::Shapefile {
            header,
            record_count,
        } => serde_json::json!({
            "format": "shapefile",
            "shape_type": header.shape_type,
            "record_count": record_count,
            "bbox": header.bbox,
            "file_bytes": header.file_bytes,
        }),
        FormatReport::GeoPackage(h) => {
            // The table list is read with bounded page reads; a file it cannot read still gets
            // its header back, with the reason, rather than failing the whole inspection.
            let (tables, tables_truncated, tables_error) = match geopackage::gpkg_contents(&data) {
                Ok(listing) => (
                    listing
                        .tables
                        .iter()
                        .map(|t| {
                            serde_json::json!({
                                "table_name": t.table_name,
                                "data_type": t.data_type,
                                "identifier": t.identifier,
                            })
                        })
                        .collect::<Vec<_>>(),
                    listing.truncated,
                    None,
                ),
                Err(e) => (Vec::new(), false, Some(e.to_string())),
            };
            serde_json::json!({
                "format": "geopackage",
                "page_size": h.page_size,
                "page_count": h.page_count,
                "application_id": h.application_id,
                "user_version": h.user_version,
                "tables": tables,
                "tables_truncated": tables_truncated,
                "tables_error": tables_error,
            })
        }
        FormatReport::GeoTiff(h) => serde_json::json!({
            "format": "geotiff",
            "width": h.width,
            "height": h.height,
            "little_endian": h.little_endian,
            "has_geokeys": h.has_geokeys,
            "has_pixel_scale": h.has_pixel_scale,
            "has_tiepoint": h.has_tiepoint,
        }),
        FormatReport::NetCdf(m) => serde_json::json!({
            "format": "netcdf",
            "version": m.version,
            "record_count": m.record_count,
            "dimensions": m.dimensions.iter().map(|d| serde_json::json!({
                "name": d.name, "length": d.length
            })).collect::<Vec<_>>(),
            "global_attribute_count": m.global_attribute_count,
            "variables": m.variables.iter().map(|v| serde_json::json!({
                "name": v.name, "nc_type": v.nc_type, "dim_ids": v.dim_ids,
                "attribute_count": v.attribute_count
            })).collect::<Vec<_>>(),
        }),
        FormatReport::NetCdf4 => serde_json::json!({ "format": "netcdf4", "parsed": false }),
        FormatReport::Unknown => {
            return Err(ApiError::Unprocessable("format is not recognised".into()))
        }
    };
    Ok(Json(
        serde_json::json!({ "metadata": metadata, "shadow": shadow_banner() }),
    ))
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ReplayResponse {
    pub upload_id: i64,
    pub dataset_code: String,
    pub parser_version: String,
    pub accepted_rows: usize,
    pub rejected_rows: usize,
    pub shadow: serde_json::Value,
}

/// Re-stages an upload from its archived bytes using the pinned parser version. The stored
/// accepted and rejected rows are replaced; the upload's status is not changed.
pub async fn replay_upload(
    axum::Extension(state): axum::Extension<IngestState>,
    Path(id): Path<i64>,
) -> Result<Json<ReplayResponse>, ApiError> {
    let archived = state
        .store
        .archived_upload(id)
        .await
        .map_err(|error| match error {
            IngestStoreError::NotFound => ApiError::NotFound,
            _ => ApiError::Unavailable,
        })?
        .ok_or(ApiError::NotFound)?;
    let spec = state
        .store
        .intake_spec(id)
        .await
        .map_err(|_| ApiError::Unavailable)?
        .ok_or(ApiError::NotFound)?;
    let parser_version = archived
        .parser_version
        .clone()
        .unwrap_or_else(|| spec.parser_version.clone());
    let specs = crate::ingest::schema::spec_for(&spec.dataset_code)
        .ok_or_else(|| ApiError::BadRequest("unknown dataset".into()))?;
    let text = std::str::from_utf8(&archived.raw_bytes)
        .map_err(|_| ApiError::BadRequest("archived bytes are not utf8".into()))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let summary = stage_csv(
        &*state.store,
        id,
        &spec.dataset_code,
        spec.schema_version,
        text,
        &specs,
    )
    .await
    .map_err(|e| match e {
        StageError::Csv(_) | StageError::NoHeader => {
            ApiError::Unprocessable("archived bytes are not valid csv".into())
        }
        StageError::Store(_) => ApiError::Unavailable,
    })?;
    Ok(Json(ReplayResponse {
        upload_id: id,
        dataset_code: spec.dataset_code,
        parser_version,
        accepted_rows: summary.accepted,
        rejected_rows: summary.rejected,
        shadow: shadow_banner(),
    }))
}
