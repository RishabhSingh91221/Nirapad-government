//! Field sync and mobile device HTTP handlers. The account comes from the session only.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::authz::enforce::AuthContext;
use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::sync::pg::PgSyncStore;
use crate::sync::{DeviceRecord, ItemResult, ItemStatus, ObservationIn, SyncError};

#[derive(Clone)]
pub struct SyncState {
    pub store: Arc<PgSyncStore>,
}

#[derive(Debug, Deserialize)]
pub struct RegisterDeviceBody {
    pub device_uuid: String,
    pub platform: String,
    #[serde(default)]
    pub app_version: String,
}

#[derive(Debug, Deserialize)]
pub struct SyncBody {
    pub device_uuid: String,
    pub observations: Vec<ObservationIn>,
}

#[derive(Debug, Serialize)]
pub struct SyncReport {
    pub results: Vec<ItemResult>,
    pub accepted: usize,
    pub duplicates: usize,
    pub shadow: serde_json::Value,
}

fn map_err(e: SyncError) -> ApiError {
    match e {
        SyncError::UnknownDevice => ApiError::NotFound,
        SyncError::UnknownUnit => ApiError::BadRequest("unknown unit".into()),
        SyncError::BatchTooLarge => ApiError::BadRequest("batch must hold 1 to 500 items".into()),
        SyncError::Invalid => ApiError::BadRequest("invalid observation or device".into()),
        SyncError::Unavailable => ApiError::Unavailable,
    }
}

#[derive(Serialize)]
pub struct DeviceResponse {
    pub id: i64,
    pub device_uuid: String,
    pub platform: String,
    pub app_version: String,
    pub shadow: serde_json::Value,
}

impl From<DeviceRecord> for DeviceResponse {
    fn from(d: DeviceRecord) -> Self {
        Self {
            id: d.id,
            device_uuid: d.device_uuid,
            platform: d.platform,
            app_version: d.app_version,
            shadow: shadow_banner(),
        }
    }
}

pub async fn register_device(
    axum::Extension(state): axum::Extension<SyncState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Json(body): Json<RegisterDeviceBody>,
) -> Result<Json<DeviceResponse>, ApiError> {
    crate::http::mobile::require_supported(&body.platform, &body.app_version)?;
    let d = state
        .store
        .register_device(
            ctx.account_id,
            &body.device_uuid,
            &body.platform,
            &body.app_version,
        )
        .await
        .map_err(map_err)?;
    Ok(Json(d.into()))
}

/// 200 when every item is new. 409 when any item replays a client id already stored: the new
/// items in the same batch are still stored, and the body says which items were duplicates.
pub async fn submit_observations(
    axum::Extension(state): axum::Extension<SyncState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Json(body): Json<SyncBody>,
) -> Result<Response, ApiError> {
    let (platform, app_version) = state
        .store
        .device_build(ctx.account_id, &body.device_uuid)
        .await
        .map_err(map_err)?;
    crate::http::mobile::require_supported(&platform, &app_version)?;
    let results = state
        .store
        .submit_observations(ctx.account_id, &body.device_uuid, &body.observations)
        .await
        .map_err(map_err)?;
    let duplicates = results
        .iter()
        .filter(|r| r.status == ItemStatus::Duplicate)
        .count();
    let report = SyncReport {
        accepted: results.len() - duplicates,
        duplicates,
        results,
        shadow: shadow_banner(),
    };
    let status = if duplicates == 0 {
        StatusCode::OK
    } else {
        StatusCode::CONFLICT
    };
    Ok((status, Json(report)).into_response())
}
