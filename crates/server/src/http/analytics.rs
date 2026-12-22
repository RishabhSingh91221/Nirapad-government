//! Governed GAMYA and SHAHR-SAANS deterministic analytics.

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::authz::enforce::AuthContext;
use crate::error::ApiError;
use crate::http::shadow_banner;
use nirapad_domain::spatial_analytics::{idw_surface, shortest_path, Edge, ObservationPoint};
use sha2::Digest;

#[derive(Clone)]
pub struct AnalyticsState {
    pub db: crate::db::Db,
}

#[derive(Debug, Deserialize)]
pub struct RouteRequest {
    pub nodes: Vec<i64>,
    pub edges: Vec<Edge>,
    pub start: i64,
    pub goal: i64,
}

#[derive(Debug, Serialize)]
pub struct RouteResponse {
    pub path: Vec<i64>,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub struct SurfaceRequest {
    pub observations: Vec<ObservationPoint>,
    pub targets: Vec<(f64, f64)>,
    #[serde(default = "default_power")]
    pub power: f64,
    pub max_distance: Option<f64>,
}

fn default_power() -> f64 {
    2.0
}

#[derive(Debug, Serialize)]
pub struct SurfaceResponse {
    pub points: Vec<nirapad_domain::spatial_analytics::IdwSurfacePoint>,
    pub limitations: &'static str,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub struct RunRequest {
    pub subsystem: String,
    pub code_version: String,
    pub boundary_version: String,
    pub input_dataset_versions: Vec<String>,
    pub parameter_set: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct RunResponse {
    pub id: i64,
    pub status: &'static str,
    pub shadow: serde_json::Value,
}

pub async fn route(Json(body): Json<RouteRequest>) -> Result<Json<RouteResponse>, ApiError> {
    let path = shortest_path(&body.nodes, &body.edges, body.start, body.goal)
        .map_err(|e| ApiError::BadRequest(format!("{e:?}")))?;
    Ok(Json(RouteResponse {
        path,
        shadow: shadow_banner(),
    }))
}

pub async fn surface(Json(body): Json<SurfaceRequest>) -> Result<Json<SurfaceResponse>, ApiError> {
    let points = idw_surface(
        &body.observations,
        &body.targets,
        body.power,
        body.max_distance,
    )
    .map_err(|e| ApiError::BadRequest(format!("{e:?}")))?;
    Ok(Json(SurfaceResponse {
        points,
        limitations:
            "Inverse-distance estimate only; not a calibrated air-quality model or forecast.",
        shadow: shadow_banner(),
    }))
}

pub async fn create_run(
    Extension(state): Extension<AnalyticsState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<RunRequest>,
) -> Result<Json<RunResponse>, ApiError> {
    if body.subsystem.trim().is_empty()
        || body.code_version.trim().is_empty()
        || body.boundary_version.trim().is_empty()
    {
        return Err(ApiError::BadRequest(
            "subsystem, code and boundary versions are required".into(),
        ));
    }
    let canonical = serde_json::json!({
        "subsystem": body.subsystem,
        "code_version": body.code_version,
        "boundary_version": body.boundary_version,
        "inputs": body.input_dataset_versions,
        "parameters": body.parameter_set,
    })
    .to_string();
    let manifest = format!("{:x}", sha2::Sha256::digest(canonical.as_bytes()));
    let c = state.db.get().await.map_err(|_| ApiError::Unavailable)?;
    let row = c
        .query_one(
            "INSERT INTO scientific_runs
             (subsystem, code_version, input_dataset_versions, boundary_version,
              parameter_set, manifest_sha256, status, created_by)
             VALUES ($1,$2,$3,$4,$5,$6,'planned',$7)
             RETURNING id",
            &[
                &body.subsystem,
                &body.code_version,
                &serde_json::to_value(body.input_dataset_versions).unwrap_or_default(),
                &body.boundary_version,
                &body.parameter_set,
                &manifest,
                &ctx.account_id,
            ],
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(RunResponse {
        id: row.get(0),
        status: "planned",
        shadow: shadow_banner(),
    }))
}
