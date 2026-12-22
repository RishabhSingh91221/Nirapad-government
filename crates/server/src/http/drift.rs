//! Configuration drift HTTP handlers (spec sections 3 and 11). Values are fingerprinted on
//! arrival and never stored or echoed back.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{extract::Path, Extension, Json};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::authz::enforce::AuthContext;
use crate::clock::Clock;
use crate::drift::{DriftError, DriftService};
use crate::error::ApiError;
use crate::http::shadow_banner;

#[derive(Clone)]
pub struct DriftState {
    pub service: DriftService,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Deserialize)]
pub struct ProposeRequest {
    pub environment: String,
    pub entries: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
pub struct CheckRequest {
    pub environment: String,
    pub running: BTreeMap<String, String>,
}

pub(crate) fn map_drift_error(e: DriftError) -> ApiError {
    match e {
        DriftError::EmptyEnvironment | DriftError::EmptyBaseline => {
            ApiError::BadRequest(e.to_string())
        }
        DriftError::NotFound | DriftError::NoBaseline => ApiError::NotFound,
        DriftError::NotPending => ApiError::Conflict,
        DriftError::SameApprover => ApiError::Forbidden,
        DriftError::Unavailable => ApiError::Unavailable,
    }
}

pub async fn propose(
    Extension(state): Extension<DriftState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<ProposeRequest>,
) -> Result<Json<Value>, ApiError> {
    let baseline = state
        .service
        .propose(
            &body.environment,
            body.entries,
            ctx.account_id,
            state.clock.now_unix(),
        )
        .await
        .map_err(map_drift_error)?;
    Ok(Json(
        json!({ "baseline": baseline, "shadow": shadow_banner() }),
    ))
}

pub async fn approve(
    Extension(state): Extension<DriftState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let baseline = state
        .service
        .approve(id, ctx.account_id, state.clock.now_unix())
        .await
        .map_err(map_drift_error)?;
    Ok(Json(
        json!({ "baseline": baseline, "shadow": shadow_banner() }),
    ))
}

pub async fn check(
    Extension(state): Extension<DriftState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<CheckRequest>,
) -> Result<Json<Value>, ApiError> {
    let report = state
        .service
        .check(
            &body.environment,
            body.running,
            ctx.account_id,
            state.clock.now_unix(),
        )
        .await
        .map_err(map_drift_error)?;
    Ok(Json(json!({ "report": report, "shadow": shadow_banner() })))
}

pub async fn checks(
    Extension(state): Extension<DriftState>,
    Path(environment): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let reports = state
        .service
        .checks(&environment, 50)
        .await
        .map_err(map_drift_error)?;
    Ok(Json(
        json!({ "checks": reports, "shadow": shadow_banner() }),
    ))
}
