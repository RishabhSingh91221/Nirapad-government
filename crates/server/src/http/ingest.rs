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
use crate::ingest::store::{IngestStore, IngestStoreError, StagedUpload, UploadStatus};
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
#[derive(Debug, Deserialize)]
pub struct UploadRequest {
    pub filename: String,
    /// Base64-encoded file content for demo; production uses multipart.
    pub content_base64: String,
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

#[derive(Debug, Deserialize)]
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

#[derive(Debug, Serialize)]
pub struct PublishResponse {
    pub status: &'static str,
    pub dataset_code: String,
    pub version_no: i32,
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

#[derive(Debug, Serialize)]
pub struct UploadResponse {
    pub id: i64,
    pub status: String,
    pub row_count: usize,
    pub accepted_rows: usize,
    pub rejected_rows: usize,
    pub sha256: String,
    pub shadow: serde_json::Value,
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
    let text = std::str::from_utf8(payload).map_err(|_| ApiError::BadRequest("not utf8".into()))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let dataset_code = body.dataset_code.clone();
    let class = match body.classification.as_str() {
        "public" => DataClass::Public,
        "internal" => DataClass::Internal,
        "restricted" => DataClass::Restricted,
        "sensitive" => DataClass::Sensitive,
        _ => return Err(ApiError::BadRequest("invalid classification".into())),
    };
    let upload = StagedUpload {
        id: 0,
        uploader_id: ctx.account_id,
        filename: body.filename,
        content_sha256: report.sha256_hex.clone(),
        byte_size: report.byte_size,
        status: UploadStatus::Staged,
        classification: class,
        row_count: report.row_count,
    };
    let created = state
        .store
        .create_upload(upload)
        .await
        .map_err(|e| match e {
            IngestStoreError::DuplicateChecksum => ApiError::Conflict,
            IngestStoreError::Unavailable => ApiError::Unavailable,
            _ => ApiError::Internal,
        })?;
    let summary = stage_csv(&*state.store, created.id, &dataset_code, text, &specs)
        .await
        .map_err(|e| match e {
            StageError::Csv(_) | StageError::NoHeader => {
                ApiError::Unprocessable("invalid csv".into())
            }
            StageError::Store(_) => ApiError::Unavailable,
        })?;
    Ok(Json(UploadResponse {
        id: created.id,
        status: "staged".into(),
        row_count: created.row_count,
        accepted_rows: summary.accepted,
        rejected_rows: summary.rejected,
        sha256: created.content_sha256,
        shadow: shadow_banner(),
    }))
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
    let parsed = parse_boundaries(text).map_err(|e| ApiError::Unprocessable(e.to_string()))?;
    let class = match body.classification.as_str() {
        "public" => DataClass::Public,
        "internal" => DataClass::Internal,
        "restricted" => DataClass::Restricted,
        "sensitive" => DataClass::Sensitive,
        _ => return Err(ApiError::BadRequest("invalid classification".into())),
    };
    let sha256 = hex::encode(Sha256::digest(data));
    let accepted_rows = parsed.accepted.len();
    let rejected_rows = parsed.rejected.len();
    let row_count = accepted_rows + rejected_rows;
    let created = state
        .store
        .create_upload(StagedUpload {
            id: 0,
            uploader_id: ctx.account_id,
            filename: body.filename.clone(),
            content_sha256: sha256.clone(),
            byte_size: data.len(),
            status: UploadStatus::Staged,
            classification: class,
            row_count,
        })
        .await
        .map_err(|e| match e {
            IngestStoreError::DuplicateChecksum => ApiError::Conflict,
            IngestStoreError::Unavailable => ApiError::Unavailable,
            _ => ApiError::Internal,
        })?;
    state
        .store
        .stage_batch(created.id, GEO_DATASET, parsed.accepted, parsed.rejected)
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(UploadResponse {
        id: created.id,
        status: "staged".into(),
        row_count,
        accepted_rows,
        rejected_rows,
        sha256,
        shadow: shadow_banner(),
    }))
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
    let class = match body.classification.as_str() {
        "public" => DataClass::Public,
        "internal" => DataClass::Internal,
        "restricted" => DataClass::Restricted,
        "sensitive" => DataClass::Sensitive,
        _ => return Err(ApiError::BadRequest("invalid classification".into())),
    };
    let sha256 = hex::encode(Sha256::digest(data));
    let accepted_rows = parsed.accepted.len();
    let rejected_rows = parsed.rejected.len();
    let row_count = accepted_rows + rejected_rows;
    let created = state
        .store
        .create_upload(StagedUpload {
            id: 0,
            uploader_id: ctx.account_id,
            filename: body.filename.clone(),
            content_sha256: sha256.clone(),
            byte_size: data.len(),
            status: UploadStatus::Staged,
            classification: class,
            row_count,
        })
        .await
        .map_err(|e| match e {
            IngestStoreError::DuplicateChecksum => ApiError::Conflict,
            IngestStoreError::Unavailable => ApiError::Unavailable,
            _ => ApiError::Internal,
        })?;
    state
        .store
        .stage_batch(
            created.id,
            &body.dataset_code,
            parsed.accepted,
            parsed.rejected,
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(UploadResponse {
        id: created.id,
        status: "staged".into(),
        row_count,
        accepted_rows,
        rejected_rows,
        sha256,
        shadow: shadow_banner(),
    }))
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
