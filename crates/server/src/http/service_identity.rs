//! Service identity HTTP handlers.

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::authz::enforce::AuthContext;
use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::service_identity::{pg::PgServiceIdentityStore, ServiceIdentity, ServiceIdentityError};
use std::sync::Arc;

#[derive(Clone)]
pub struct ServiceIdentityState {
    pub store: Arc<PgServiceIdentityStore>,
}

#[derive(Debug, Deserialize)]
pub struct CreateServiceIdentityRequest {
    pub name: String,
    pub scope: String,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct RevokeServiceIdentityRequest {
    pub credential_sha256: String,
}

#[derive(Debug, Serialize)]
pub struct ServiceIdentityResponse {
    pub identity: ServiceIdentity,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct ServiceIdentityListResponse {
    pub identities: Vec<ServiceIdentity>,
    pub shadow: serde_json::Value,
}

fn map_error(error: ServiceIdentityError) -> ApiError {
    match error {
        ServiceIdentityError::Invalid => ApiError::BadRequest("invalid service identity".into()),
        ServiceIdentityError::NotFound => ApiError::NotFound,
        ServiceIdentityError::Unavailable => ApiError::Unavailable,
    }
}

pub async fn create(
    Extension(state): Extension<ServiceIdentityState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<CreateServiceIdentityRequest>,
) -> Result<Json<ServiceIdentityResponse>, ApiError> {
    let identity = state
        .store
        .create(&body.name, &body.scope, ctx.account_id, body.expires_at)
        .await
        .map_err(map_error)?;
    Ok(Json(ServiceIdentityResponse {
        identity,
        shadow: shadow_banner(),
    }))
}

pub async fn list(
    Extension(state): Extension<ServiceIdentityState>,
) -> Result<Json<ServiceIdentityListResponse>, ApiError> {
    let identities = state.store.list().await.map_err(map_error)?;
    Ok(Json(ServiceIdentityListResponse {
        identities,
        shadow: shadow_banner(),
    }))
}

pub async fn revoke(
    Extension(state): Extension<ServiceIdentityState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    Json(body): Json<RevokeServiceIdentityRequest>,
) -> Result<Json<ServiceIdentityResponse>, ApiError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let identity = state
        .store
        .revoke(id, now, &body.credential_sha256)
        .await
        .map_err(map_error)?;
    Ok(Json(ServiceIdentityResponse {
        identity,
        shadow: shadow_banner(),
    }))
}
