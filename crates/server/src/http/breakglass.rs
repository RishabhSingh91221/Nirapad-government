//! Break-glass HTTP handlers (spec D10). Requesting needs the super-administrator role and no
//! standing access. Approving needs an administrator who is not elevated by a grant themselves.

use axum::{extract::Path, Extension, Json};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::authz::enforce::AuthContext;
use crate::breakglass::{self, BreakGlassError};
use crate::clock::Clock;
use crate::db::Db;
use crate::error::ApiError;
use crate::http::shadow_banner;
use std::sync::Arc;

#[derive(Clone)]
pub struct BreakGlassState {
    pub db: Db,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Deserialize)]
pub struct RequestBody {
    pub reason: String,
}

fn map(e: BreakGlassError) -> ApiError {
    match e {
        BreakGlassError::BadReason => ApiError::BadRequest(e.to_string()),
        BreakGlassError::NotFound => ApiError::NotFound,
        BreakGlassError::NotPending => ApiError::Conflict,
        BreakGlassError::SameApprover => ApiError::Forbidden,
        BreakGlassError::Unavailable => ApiError::Unavailable,
    }
}

pub async fn request(
    Extension(state): Extension<BreakGlassState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<RequestBody>,
) -> Result<Json<Value>, ApiError> {
    let id = breakglass::request(
        &state.db,
        ctx.account_id,
        &body.reason,
        state.clock.now_unix(),
    )
    .await
    .map_err(map)?;
    Ok(Json(json!({
        "request_id": id,
        "status": "pending",
        "shadow": shadow_banner(),
    })))
}

pub async fn approve(
    Extension(state): Extension<BreakGlassState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    // An elevated account is not an approver: it holds administrator access only through a grant.
    if ctx.elevated {
        return Err(ApiError::Forbidden);
    }
    let until = breakglass::approve(&state.db, id, ctx.account_id, state.clock.now_unix())
        .await
        .map_err(map)?;
    Ok(Json(json!({
        "request_id": id,
        "status": "approved",
        "active_until": until,
        "shadow": shadow_banner(),
    })))
}
