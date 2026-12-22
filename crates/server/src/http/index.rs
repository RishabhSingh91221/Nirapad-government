use axum::Json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::index_store::service::{IndexService, IndexServiceError, IndexStore};
use nirapad_domain::index::{Component, IndexInput, WeightSet};

#[derive(Clone)]
pub struct IndexState {
    pub store: Arc<dyn IndexStore>,
}

#[derive(Debug, Deserialize)]
pub struct ProposeWeightsRequest {
    pub weights: Vec<WeightEntry>,
}

#[derive(Debug, Deserialize)]
pub struct WeightEntry {
    pub component: String,
    pub weight: f64,
}

#[derive(Debug, Deserialize)]
pub struct ComputeRequest {
    pub scores: Vec<ScoreEntry>,
}

#[derive(Debug, Deserialize)]
pub struct ScoreEntry {
    pub component: String,
    pub score: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct VersionResponse {
    pub version: i64,
    pub status: String,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct ComputeResponse {
    pub score: f64,
    pub coverage: usize,
    pub shadow: serde_json::Value,
}

fn parse_component(s: &str) -> Result<Component, ApiError> {
    match s {
        "service_access" => Ok(Component::ServiceAccess),
        "hazard_exposure" => Ok(Component::HazardExposure),
        "environmental_quality" => Ok(Component::EnvironmentalQuality),
        "agricultural_stability" => Ok(Component::AgriculturalStability),
        "urban_environment" => Ok(Component::UrbanEnvironment),
        "climate_vulnerability" => Ok(Component::ClimateVulnerability),
        _ => Err(ApiError::BadRequest("unknown component".into())),
    }
}

pub async fn propose_weights(
    axum::Extension(state): axum::Extension<IndexState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
    Json(body): Json<ProposeWeightsRequest>,
) -> Result<Json<VersionResponse>, ApiError> {
    if body.weights.len() != 6 {
        return Err(ApiError::BadRequest("exactly 6 weights required".into()));
    }
    let mut weights = [(Component::ServiceAccess, 0.0); 6];
    for (i, e) in body.weights.iter().enumerate() {
        weights[i] = (parse_component(&e.component)?, e.weight);
    }
    let ws = WeightSet {
        version: 0,
        weights,
    };
    let v = state
        .store
        .create_version(ws, ctx.account_id)
        .await
        .map_err(|_| ApiError::BadRequest("invalid weights".into()))?;
    Ok(Json(VersionResponse {
        version: v.version,
        status: "proposed".into(),
        shadow: shadow_banner(),
    }))
}

pub async fn approve_weights(
    axum::Extension(state): axum::Extension<IndexState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
    axum::extract::Path(version): axum::extract::Path<i64>,
) -> Result<Json<VersionResponse>, ApiError> {
    let v = state
        .store
        .approve_version(version, ctx.account_id)
        .await
        .map_err(|e| match e {
            IndexServiceError::NotFound => ApiError::NotFound,
            IndexServiceError::Unavailable => ApiError::Unavailable,
            _ => ApiError::Forbidden,
        })?;
    Ok(Json(VersionResponse {
        version: v.version,
        status: "approved".into(),
        shadow: shadow_banner(),
    }))
}

pub async fn compute_index(
    axum::Extension(state): axum::Extension<IndexState>,
    Json(body): Json<ComputeRequest>,
) -> Result<Json<ComputeResponse>, ApiError> {
    let mut inputs = Vec::new();
    for s in &body.scores {
        inputs.push(IndexInput {
            component: parse_component(&s.component)?,
            score: s.score,
        });
    }
    let r = IndexService::compute(&*state.store, &inputs)
        .await
        .map_err(|_| ApiError::Conflict)?;
    Ok(Json(ComputeResponse {
        score: r.score,
        coverage: r.coverage,
        shadow: shadow_banner(),
    }))
}

pub async fn current_index(
    axum::Extension(state): axum::Extension<IndexState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let latest = state
        .store
        .latest_approved()
        .await
        .map_err(|_| ApiError::Internal)?;
    Ok(Json(serde_json::json!({
        "version": latest.as_ref().map(|v| v.version),
        "status": latest.as_ref().map(|_| "approved"),
        "shadow": shadow_banner(),
    })))
}
