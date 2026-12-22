use axum::{extract::Path, Json};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::citizen::service::{
    CitizenService, CitizenServiceError, CitizenStore, ModerationDecision,
};
use crate::error::ApiError;
use crate::http::shadow_banner;

#[derive(Clone)]
pub struct CitizenHttpState {
    pub store: Arc<dyn CitizenStore>,
}

/// The submitter is the session's account. No user id is read from the request.
#[derive(Debug, Deserialize)]
pub struct SubmitRequest {
    pub unit_id: i64,
    pub category: String,
    pub body: String,
    pub day: i32,
}

#[derive(Debug, Deserialize)]
pub struct DecisionBody {
    pub decision: String,
}

#[derive(Debug, Serialize)]
pub struct RecResponse {
    pub id: i64,
    pub unit_id: i64,
    pub category: String,
    pub body: String,
    pub review_priority: bool,
    pub decision: Option<String>,
    pub shadow: serde_json::Value,
}

pub async fn submit(
    axum::Extension(state): axum::Extension<CitizenHttpState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
    Json(body): Json<SubmitRequest>,
) -> Result<Json<RecResponse>, ApiError> {
    let r = CitizenService::submit(
        &*state.store,
        ctx.account_id,
        body.unit_id,
        &body.category,
        &body.body,
        body.day,
    )
    .await
    .map_err(|e| match e {
        CitizenServiceError::EmptyBody => ApiError::BadRequest("empty body".into()),
        CitizenServiceError::NotFound => ApiError::BadRequest("unknown unit".into()),
        _ => ApiError::Internal,
    })?;
    Ok(Json(to_resp(&r)))
}

pub async fn list_mine(
    axum::Extension(state): axum::Extension<CitizenHttpState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
) -> Result<Json<Vec<RecResponse>>, ApiError> {
    let list = state
        .store
        .list_for_user(ctx.account_id)
        .await
        .map_err(|_| ApiError::Internal)?;
    Ok(Json(list.iter().map(to_resp).collect()))
}

pub async fn decide(
    axum::Extension(state): axum::Extension<CitizenHttpState>,
    Path(id): Path<i64>,
    Json(body): Json<DecisionBody>,
) -> Result<Json<RecResponse>, ApiError> {
    let decision = match body.decision.as_str() {
        "accepted" => ModerationDecision::Accepted,
        "rejected" => ModerationDecision::Rejected,
        _ => {
            return Err(ApiError::BadRequest(
                "decision must be accepted|rejected".into(),
            ))
        }
    };
    let r = state
        .store
        .decide(id, decision)
        .await
        .map_err(|e| match e {
            CitizenServiceError::NotFound => ApiError::NotFound,
            CitizenServiceError::AlreadyDecided => ApiError::Conflict,
            _ => ApiError::Internal,
        })?;
    Ok(Json(to_resp(&r)))
}

fn to_resp(r: &crate::citizen::service::Recommendation) -> RecResponse {
    RecResponse {
        id: r.id,
        unit_id: r.unit_id,
        category: r.category.clone(),
        body: r.body.clone(),
        review_priority: r.review_priority,
        decision: r.decision.map(|d| match d {
            ModerationDecision::Accepted => "accepted".into(),
            ModerationDecision::Rejected => "rejected".into(),
        }),
        shadow: shadow_banner(),
    }
}
