//! Incident HTTP handlers (spec section 11). Closure requires step-up, and the timeline is
//! append-only.

use std::sync::Arc;

use axum::{extract::Path, Extension, Json};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::authz::enforce::AuthContext;
use crate::clock::Clock;
use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::incidents::{IncidentError, IncidentService, Severity};

#[derive(Clone)]
pub struct IncidentState {
    pub service: IncidentService,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Deserialize)]
pub struct OpenRequest {
    pub title: String,
    pub severity: String,
    pub owner_id: i64,
}

#[derive(Debug, Deserialize)]
pub struct TextRequest {
    pub text: String,
}

pub(crate) fn map_incident_error(e: IncidentError) -> ApiError {
    match e {
        IncidentError::EmptyTitle | IncidentError::EmptyText => ApiError::BadRequest(e.to_string()),
        IncidentError::NotFound => ApiError::NotFound,
        IncidentError::InvalidTransition(_) => ApiError::Conflict,
        IncidentError::Unavailable => ApiError::Unavailable,
    }
}

pub async fn list(Extension(state): Extension<IncidentState>) -> Result<Json<Value>, ApiError> {
    let incidents = state.service.list(100).await.map_err(map_incident_error)?;
    Ok(Json(
        json!({ "incidents": incidents, "shadow": shadow_banner() }),
    ))
}

pub async fn open(
    Extension(state): Extension<IncidentState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<OpenRequest>,
) -> Result<Json<Value>, ApiError> {
    let severity = Severity::parse(&body.severity).ok_or_else(|| {
        ApiError::BadRequest("severity must be low, medium, high or critical".into())
    })?;
    let incident = state
        .service
        .open(
            &body.title,
            severity,
            body.owner_id,
            ctx.account_id,
            state.clock.now_unix(),
        )
        .await
        .map_err(map_incident_error)?;
    Ok(Json(
        json!({ "incident": incident, "shadow": shadow_banner() }),
    ))
}

pub async fn get(
    Extension(state): Extension<IncidentState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let incident = state.service.get(id).await.map_err(map_incident_error)?;
    let events = state.service.events(id).await.map_err(map_incident_error)?;
    Ok(Json(
        json!({ "incident": incident, "events": events, "shadow": shadow_banner() }),
    ))
}

pub async fn note(
    Extension(state): Extension<IncidentState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<TextRequest>,
) -> Result<Json<Value>, ApiError> {
    let event = state
        .service
        .note(id, ctx.account_id, &body.text, state.clock.now_unix())
        .await
        .map_err(map_incident_error)?;
    Ok(Json(json!({ "event": event, "shadow": shadow_banner() })))
}

pub async fn contain(
    Extension(state): Extension<IncidentState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<TextRequest>,
) -> Result<Json<Value>, ApiError> {
    let incident = state
        .service
        .contain(id, ctx.account_id, &body.text, state.clock.now_unix())
        .await
        .map_err(map_incident_error)?;
    Ok(Json(
        json!({ "incident": incident, "shadow": shadow_banner() }),
    ))
}

pub async fn close(
    Extension(state): Extension<IncidentState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<TextRequest>,
) -> Result<Json<Value>, ApiError> {
    let incident = state
        .service
        .close(id, ctx.account_id, &body.text, state.clock.now_unix())
        .await
        .map_err(map_incident_error)?;
    Ok(Json(
        json!({ "incident": incident, "shadow": shadow_banner() }),
    ))
}
