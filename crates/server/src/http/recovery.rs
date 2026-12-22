//! Passkey recovery HTTP handlers (spec 4.4).

use std::sync::Arc;

use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::authz::enforce::AuthContext;
use crate::clock::Clock;
use crate::db::Db;
use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::identity::accounts;
use crate::identity::password::verify_password;
use crate::recovery::{self, RecoveryError};

#[derive(Clone)]
pub struct RecoveryState {
    pub db: Db,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Deserialize)]
pub struct IssueBody {
    pub account_id: i64,
}

#[derive(Debug, Deserialize)]
pub struct RedeemBody {
    pub username: String,
    pub password: String,
    pub token: String,
}

fn map(e: RecoveryError) -> ApiError {
    match e {
        RecoveryError::SameAccount => ApiError::Forbidden,
        RecoveryError::Invalid => ApiError::Unauthorized,
        RecoveryError::Unavailable => ApiError::Unavailable,
    }
}

pub async fn issue(
    Extension(state): Extension<RecoveryState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<IssueBody>,
) -> Result<Json<Value>, ApiError> {
    let (token, expires_at) = recovery::issue(
        &state.db,
        ctx.account_id,
        body.account_id,
        state.clock.now_unix(),
    )
    .await
    .map_err(map)?;
    // The token is shown once. Only its hash is stored.
    Ok(Json(json!({
        "account_id": body.account_id,
        "recovery_token": token,
        "expires_at": expires_at,
        "shadow": shadow_banner(),
    })))
}

pub async fn redeem(
    Extension(state): Extension<RecoveryState>,
    Json(body): Json<RedeemBody>,
) -> Result<Json<Value>, ApiError> {
    // Password first: a token is never spent on a wrong password. Failures are generic.
    let account = accounts::find_by_email(&state.db, &body.username)
        .await
        .map_err(|_| ApiError::Unavailable)?
        .ok_or(ApiError::Unauthorized)?;
    verify_password(&body.password, &account.password_hash).map_err(|_| ApiError::Unauthorized)?;
    recovery::redeem(&state.db, &body.token, account.id, state.clock.now_unix())
        .await
        .map_err(map)?;
    Ok(Json(json!({
        "status": "recovery_redeemed",
        "next": "sign in with password and one-time code, then enrol a new passkey",
        "shadow": shadow_banner(),
    })))
}
