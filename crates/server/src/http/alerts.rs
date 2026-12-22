//! Shadow alert HTTP handlers. No dispatch endpoint exists.

use axum::{extract::Path, Json};
use serde::{Deserialize, Serialize};

use crate::alerts::service::{AlertService, AlertServiceError, AlertStore};
use crate::error::ApiError;
use crate::http::shadow_banner;
use nirapad_domain::hazard::HazardState;
use std::sync::Arc;

#[derive(Clone)]
pub struct AlertState {
    pub store: Arc<dyn AlertStore>,
}

#[derive(Debug, Deserialize)]
pub struct CreateAlertRequest {
    pub unit_id: i64,
    pub level: String,
}

#[derive(Debug, Deserialize)]
pub struct DecisionRequest {
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct AlertResponse {
    pub id: i64,
    pub unit_id: i64,
    pub state: String,
    pub level: String,
    pub requester_id: i64,
    pub shadow: serde_json::Value,
}

fn level_from_str(s: &str) -> Result<HazardState, ApiError> {
    match s.to_ascii_uppercase().as_str() {
        "NORMAL" => Ok(HazardState::Normal),
        "WATCH" => Ok(HazardState::Watch),
        "WARNING" => Ok(HazardState::Warning),
        "EMERGENCY" => Ok(HazardState::Emergency),
        _ => Err(ApiError::BadRequest("invalid level".into())),
    }
}

fn level_to_str(l: HazardState) -> &'static str {
    match l {
        HazardState::Normal => "NORMAL",
        HazardState::Watch => "WATCH",
        HazardState::Warning => "WARNING",
        HazardState::Emergency => "EMERGENCY",
    }
}

fn state_to_str(s: nirapad_domain::alert::AlertState) -> &'static str {
    match s {
        nirapad_domain::alert::AlertState::Draft => "draft",
        nirapad_domain::alert::AlertState::PendingApproval => "pending_approval",
        nirapad_domain::alert::AlertState::ApprovedShadow => "approved_shadow",
        nirapad_domain::alert::AlertState::Rejected => "rejected",
        nirapad_domain::alert::AlertState::Superseded => "superseded",
        nirapad_domain::alert::AlertState::Expired => "expired",
    }
}

fn map_err(e: AlertServiceError) -> ApiError {
    match e {
        AlertServiceError::NotFound => ApiError::NotFound,
        AlertServiceError::NotPending => ApiError::Conflict,
        AlertServiceError::RejectReasonRequired => ApiError::BadRequest("reason required".into()),
        AlertServiceError::Unavailable => ApiError::Unavailable,
        // Detail is not leaked for authz; every other refusal is a plain Forbidden.
        AlertServiceError::Approval(_) => ApiError::Forbidden,
    }
}

pub async fn create_alert(
    axum::Extension(state): axum::Extension<AlertState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
    Json(body): Json<CreateAlertRequest>,
) -> Result<Json<AlertResponse>, ApiError> {
    let level = level_from_str(&body.level)?;
    let alert = AlertService::create_draft(&*state.store, body.unit_id, level, ctx.account_id)
        .await
        .map_err(map_err)?;
    Ok(Json(AlertResponse {
        id: alert.id,
        unit_id: alert.unit_id,
        state: state_to_str(alert.state).into(),
        level: level_to_str(alert.level).into(),
        requester_id: alert.requester_id,
        shadow: shadow_banner(),
    }))
}

pub async fn get_alert(
    axum::Extension(state): axum::Extension<AlertState>,
    Path(id): Path<i64>,
) -> Result<Json<AlertResponse>, ApiError> {
    let alert = state.store.get(id).await.map_err(map_err)?;
    Ok(Json(AlertResponse {
        id: alert.id,
        unit_id: alert.unit_id,
        state: state_to_str(alert.state).into(),
        level: level_to_str(alert.level).into(),
        requester_id: alert.requester_id,
        shadow: shadow_banner(),
    }))
}

pub async fn approve_alert(
    axum::Extension(state): axum::Extension<AlertState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<AlertResponse>, ApiError> {
    let alert = AlertService::approve(&*state.store, id, ctx.account_id)
        .await
        .map_err(map_err)?;
    Ok(Json(AlertResponse {
        id: alert.id,
        unit_id: alert.unit_id,
        state: state_to_str(alert.state).into(),
        level: level_to_str(alert.level).into(),
        requester_id: alert.requester_id,
        shadow: shadow_banner(),
    }))
}

pub async fn reject_alert(
    axum::Extension(state): axum::Extension<AlertState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<DecisionRequest>,
) -> Result<Json<AlertResponse>, ApiError> {
    let alert = AlertService::reject(&*state.store, id, ctx.account_id, &body.reason)
        .await
        .map_err(map_err)?;
    Ok(Json(AlertResponse {
        id: alert.id,
        unit_id: alert.unit_id,
        state: state_to_str(alert.state).into(),
        level: level_to_str(alert.level).into(),
        requester_id: alert.requester_id,
        shadow: shadow_banner(),
    }))
}

/// Marker: this module intentionally defines no dispatch handler.
/// Boundary tests scan for routes named dispatch/send/sms/push/webhook.
pub const NO_DISPATCH: bool = true;
