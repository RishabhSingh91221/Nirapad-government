//! Erasure request handler. The request is recorded with its requester; the erasure itself runs
//! in the retention job, so a slow storage service never holds up an HTTP request.

use axum::{extract::Path, Json};
use serde::{Deserialize, Serialize};

use crate::authz::enforce::AuthContext;
use crate::db::Db;
use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::privacy::{self, PrivacyError};

#[derive(Clone)]
pub struct PrivacyState {
    pub db: Db,
}

#[derive(Debug, Serialize)]
pub struct ErasureResponse {
    pub user_id: i64,
    pub status: &'static str,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub struct RetentionPolicyRequest {
    pub data_class: String,
    pub retention_days: i64,
    pub purpose: String,
    pub effective_at: i64,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct RetentionPolicyResponse {
    pub id: i64,
    pub status: &'static str,
    pub shadow: serde_json::Value,
}

pub async fn request_erasure(
    axum::Extension(state): axum::Extension<PrivacyState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Path(user_id): Path<i64>,
) -> Result<Json<ErasureResponse>, ApiError> {
    if user_id == ctx.account_id {
        return Err(ApiError::BadRequest(
            "an administrator cannot erase their own account".into(),
        ));
    }
    let created = privacy::request_erasure(&state.db, user_id, ctx.account_id)
        .await
        .map_err(|e| match e {
            PrivacyError::UnknownUser => ApiError::NotFound,
            PrivacyError::ProtectedAccount => ApiError::Forbidden,
            PrivacyError::Unavailable | PrivacyError::Storage => ApiError::Unavailable,
        })?;
    Ok(Json(ErasureResponse {
        user_id,
        status: if created {
            "requested"
        } else {
            "already_requested"
        },
        shadow: shadow_banner(),
    }))
}

pub async fn set_retention(
    axum::Extension(state): axum::Extension<PrivacyState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Json(body): Json<RetentionPolicyRequest>,
) -> Result<Json<RetentionPolicyResponse>, ApiError> {
    if !matches!(
        body.data_class.as_str(),
        "public" | "internal" | "restricted" | "sensitive"
    ) || body.retention_days <= 0
        || !(3..=512).contains(&body.purpose.len())
        || body.effective_at <= 0
        || body
            .expires_at
            .is_some_and(|value| value <= body.effective_at)
    {
        return Err(ApiError::BadRequest("invalid retention policy".into()));
    }
    let c = state.db.get().await.map_err(|_| ApiError::Unavailable)?;
    let row = c
        .query_one(
            "INSERT INTO data_retention_policies
             (data_class, retention_days, purpose, approved_by, effective_at, expires_at)
             VALUES ($1,$2,$3,$4,$5,$6)
             ON CONFLICT (data_class) WHERE withdrawn_at IS NULL DO UPDATE
                SET retention_days = EXCLUDED.retention_days,
                    purpose = EXCLUDED.purpose,
                    approved_by = EXCLUDED.approved_by,
                    effective_at = EXCLUDED.effective_at,
                    expires_at = EXCLUDED.expires_at
             RETURNING id",
            &[
                &body.data_class,
                &body.retention_days,
                &body.purpose,
                &ctx.account_id,
                &body.effective_at,
                &body.expires_at,
            ],
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(RetentionPolicyResponse {
        id: row.get(0),
        status: "active",
        shadow: shadow_banner(),
    }))
}
