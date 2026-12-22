use axum::Json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::audit::store::AuditStore;
use crate::authz::enforce::AuthContext;
use crate::error::ApiError;
use crate::http::shadow_banner;

#[derive(Clone)]
pub struct AuditHttpState {
    pub store: Arc<dyn AuditStore>,
}

#[derive(Debug, Deserialize)]
pub struct AppendRequest {
    pub actor: String,
    pub action: String,
    pub detail: String,
    pub correlation_id: String,
    pub occurred_at_unix: i64,
}

#[derive(Debug, Serialize)]
pub struct AppendResponse {
    pub seq: u64,
    pub hash: String,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct VerifyResponse {
    pub valid: bool,
    pub length: usize,
    pub shadow: serde_json::Value,
}

pub async fn append_event(
    axum::Extension(state): axum::Extension<AuditHttpState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Json(body): Json<AppendRequest>,
) -> Result<Json<AppendResponse>, ApiError> {
    // The actor is the authenticated caller, never a name supplied in the body.
    let actor = format!("account:{}", ctx.account_id);
    let rec = state
        .store
        .append(
            &actor,
            &body.action,
            &body.detail,
            &body.correlation_id,
            body.occurred_at_unix,
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(AppendResponse {
        seq: rec.event.seq,
        hash: rec.hash,
        shadow: shadow_banner(),
    }))
}

pub async fn verify_chain(
    axum::Extension(state): axum::Extension<AuditHttpState>,
) -> Result<Json<VerifyResponse>, ApiError> {
    let valid = state.store.verify().await.is_ok();
    let length = state.store.len().await.map_err(|_| ApiError::Unavailable)?;
    Ok(Json(VerifyResponse {
        valid,
        length,
        shadow: shadow_banner(),
    }))
}
