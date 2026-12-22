//! NAKSHA HTTP handlers.

use axum::{extract::Path, Json};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::maps::gate::layer_releasable;
use crate::maps::package::{build_package_manifest, LayerProvenance, PackageStatus};
use crate::maps::store::{MapStore, MapStoreError};

#[derive(Clone)]
pub struct MapHttpState {
    pub store: Arc<dyn MapStore>,
    pub db: crate::db::Db,
}

#[derive(Debug, Deserialize)]
pub struct CreatePackageRequest {
    pub package_id: String,
    pub district_code: String,
    pub layers: Vec<LayerInput>,
    pub code_commit: String,
    pub built_at_unix: i64,
    pub ttl_secs: i64,
}

#[derive(Debug, Deserialize)]
pub struct LayerInput {
    pub layer_id: String,
    pub source_dataset_version: i64,
    pub data_timestamp_unix: i64,
    #[serde(default = "default_crs")]
    pub crs: String,
    #[serde(default)]
    pub legend: String,
    #[serde(default = "default_nodata")]
    pub no_data_treatment: String,
}

fn default_crs() -> String {
    "EPSG:4326".into()
}
fn default_nodata() -> String {
    "hatched".into()
}

#[derive(Debug, Serialize)]
pub struct PackageResponse {
    pub id: i64,
    pub package_id: String,
    pub district_code: String,
    pub status: String,
    pub content_sha256: String,
    pub expires_at_unix: i64,
    pub shadow: serde_json::Value,
}

fn status_str(s: PackageStatus) -> &'static str {
    match s {
        PackageStatus::Building => "building",
        PackageStatus::Ready => "ready",
        PackageStatus::Published => "published",
        PackageStatus::Expired => "expired",
        PackageStatus::Failed => "failed",
    }
}

pub async fn create_package(
    axum::Extension(state): axum::Extension<MapHttpState>,
    Json(body): Json<CreatePackageRequest>,
) -> Result<Json<PackageResponse>, ApiError> {
    let layers: Vec<LayerProvenance> = body
        .layers
        .into_iter()
        .map(|l| LayerProvenance {
            layer_id: l.layer_id,
            source_dataset_version: l.source_dataset_version,
            data_timestamp_unix: l.data_timestamp_unix,
            crs: l.crs,
            legend: l.legend,
            no_data_treatment: l.no_data_treatment,
        })
        .collect();
    // Every layer must be a published version whose quality gate passed (GUNAVATTA).
    for layer in &layers {
        let version = i32::try_from(layer.source_dataset_version)
            .map_err(|_| ApiError::BadRequest("invalid source version".into()))?;
        let released = layer_releasable(&state.db, &layer.layer_id, version)
            .await
            .map_err(|_| ApiError::Unavailable)?;
        if !released {
            return Err(ApiError::Unprocessable(format!(
                "layer {} is not released",
                layer.layer_id
            )));
        }
    }
    let manifest = build_package_manifest(
        &body.package_id,
        &body.district_code,
        layers,
        &body.code_commit,
        body.built_at_unix,
        body.ttl_secs,
        true, // established by the release gate above
    )
    .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let pkg = state.store.create(manifest).await.map_err(|e| match e {
        MapStoreError::Duplicate => ApiError::Conflict,
        _ => ApiError::Internal,
    })?;
    Ok(Json(PackageResponse {
        id: pkg.id,
        package_id: pkg.manifest.package_id,
        district_code: pkg.manifest.district_code,
        status: status_str(pkg.manifest.status).into(),
        content_sha256: pkg.manifest.content_sha256,
        expires_at_unix: pkg.manifest.expires_at_unix,
        shadow: shadow_banner(),
    }))
}

pub async fn get_package(
    axum::Extension(state): axum::Extension<MapHttpState>,
    Path(id): Path<i64>,
) -> Result<Json<PackageResponse>, ApiError> {
    let pkg = state.store.get(id).await.map_err(|_| ApiError::NotFound)?;
    Ok(Json(PackageResponse {
        id: pkg.id,
        package_id: pkg.manifest.package_id,
        district_code: pkg.manifest.district_code,
        status: status_str(pkg.manifest.status).into(),
        content_sha256: pkg.manifest.content_sha256,
        expires_at_unix: pkg.manifest.expires_at_unix,
        shadow: shadow_banner(),
    }))
}

pub async fn publish_package(
    axum::Extension(state): axum::Extension<MapHttpState>,
    Path(id): Path<i64>,
) -> Result<Json<PackageResponse>, ApiError> {
    let pkg = state.store.publish(id).await.map_err(|e| match e {
        MapStoreError::NotFound => ApiError::NotFound,
        MapStoreError::NotReady => ApiError::Conflict,
        MapStoreError::AlreadyPublished => ApiError::Conflict,
        MapStoreError::Duplicate => ApiError::Conflict,
        MapStoreError::Unavailable => ApiError::Unavailable,
    })?;
    Ok(Json(PackageResponse {
        id: pkg.id,
        package_id: pkg.manifest.package_id,
        district_code: pkg.manifest.district_code,
        status: status_str(pkg.manifest.status).into(),
        content_sha256: pkg.manifest.content_sha256,
        expires_at_unix: pkg.manifest.expires_at_unix,
        shadow: shadow_banner(),
    }))
}
