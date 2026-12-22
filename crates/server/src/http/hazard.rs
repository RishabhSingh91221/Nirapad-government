use axum::{extract::Path, Json};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::error::ApiError;
use crate::hazard::service::{HazardService, HazardServiceError, HazardStore, UnitHazardState};
use crate::http::shadow_banner;
use nirapad_domain::hazard::ThresholdSet;

#[derive(Clone)]
pub struct HazardState {
    pub store: Arc<dyn HazardStore>,
}

#[derive(Debug, Deserialize)]
pub struct ProposeThresholdsRequest {
    pub watch: f64,
    pub warning: f64,
    pub emergency: f64,
    #[serde(default)]
    pub hysteresis: f64,
}

#[derive(Debug, Deserialize)]
pub struct EvaluateRequest {
    pub level_m: f64,
    pub evaluated_at: i64,
}

#[derive(Debug, Serialize)]
pub struct ThresholdResponse {
    pub id: i64,
    pub status: String,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct EvaluateResponse {
    pub unit_id: i64,
    pub from_state: String,
    pub to_state: String,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct UnitStateResponse {
    pub unit_id: i64,
    pub state: Option<String>,
    pub last_level: Option<f64>,
    pub updated_at: Option<i64>,
    pub shadow: serde_json::Value,
}

fn state_name(s: nirapad_domain::hazard::HazardState) -> String {
    format!("{:?}", s).to_ascii_uppercase()
}

pub async fn propose_thresholds(
    axum::Extension(state): axum::Extension<HazardState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
    Json(body): Json<ProposeThresholdsRequest>,
) -> Result<Json<ThresholdResponse>, ApiError> {
    let ts = ThresholdSet {
        version: 0,
        watch: body.watch,
        warning: body.warning,
        emergency: body.emergency,
        hysteresis: body.hysteresis,
    };
    let v = state
        .store
        .propose_thresholds(ts, ctx.account_id)
        .await
        .map_err(|_| ApiError::BadRequest("invalid thresholds".into()))?;
    Ok(Json(ThresholdResponse {
        id: v.id,
        status: "proposed".into(),
        shadow: shadow_banner(),
    }))
}

pub async fn approve_thresholds(
    axum::Extension(state): axum::Extension<HazardState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<ThresholdResponse>, ApiError> {
    let v = state
        .store
        .approve_thresholds(id, ctx.account_id)
        .await
        .map_err(|e| match e {
            HazardServiceError::NotFound => ApiError::NotFound,
            HazardServiceError::NotProposed => ApiError::Conflict,
            HazardServiceError::Unavailable => ApiError::Unavailable,
            _ => ApiError::Forbidden,
        })?;
    Ok(Json(ThresholdResponse {
        id: v.id,
        status: "approved".into(),
        shadow: shadow_banner(),
    }))
}

pub async fn evaluate_unit(
    axum::Extension(state): axum::Extension<HazardState>,
    Path(unit_id): Path<i64>,
    Json(body): Json<EvaluateRequest>,
) -> Result<Json<EvaluateResponse>, ApiError> {
    let (from, to) =
        HazardService::evaluate(&*state.store, unit_id, body.level_m, body.evaluated_at)
            .await
            .map_err(|e| match e {
                HazardServiceError::NotFound => ApiError::NotFound,
                HazardServiceError::Unavailable => ApiError::Unavailable,
                _ => ApiError::Conflict,
            })?;
    Ok(Json(EvaluateResponse {
        unit_id,
        from_state: state_name(from),
        to_state: state_name(to),
        shadow: shadow_banner(),
    }))
}

/// Current hazard state of one unit (GET /v1/hazard/units/:id).
pub async fn get_unit_state(
    axum::Extension(state): axum::Extension<HazardState>,
    Path(unit_id): Path<i64>,
) -> Result<Json<UnitStateResponse>, ApiError> {
    let s: Option<UnitHazardState> = state
        .store
        .get_unit_state(unit_id)
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(UnitStateResponse {
        unit_id,
        state: s.as_ref().map(|s| state_name(s.state)),
        last_level: s.as_ref().map(|s| s.last_level),
        updated_at: s.as_ref().map(|s| s.updated_at),
        shadow: shadow_banner(),
    }))
}
