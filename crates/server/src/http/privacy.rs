//! Erasure request handler. The request is recorded with its requester; the erasure itself runs
//! in the retention job, so a slow storage service never holds up an HTTP request.

use axum::{extract::Path, Json};
use serde::Serialize;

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
