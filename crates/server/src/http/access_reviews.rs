//! Access review HTTP handlers (PEHCHAAN-KAVACH, migration 0033). Rules are in
//! `nirapad_domain::access_review`; these handlers only translate. Step-up and role checks come
//! from the route policy table.

use std::sync::Arc;

use axum::{extract::Path, Extension, Json};
use nirapad_domain::access_review::{Decision, Grant};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::access_review::pg::{AccessReviewError, PgAccessReviewStore};
use crate::authz::enforce::AuthContext;
use crate::clock::Clock;
use crate::error::ApiError;
use crate::http::{shadow_banner_typed, ShadowBanner};

#[derive(Clone)]
pub struct AccessReviewState {
    pub store: Arc<PgAccessReviewStore>,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReviewItemRequest {
    pub subject_id: i64,
    pub role: String,
    pub scope: String,
    pub reviewer_id: i64,
    pub due_at: i64,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct OpenCycleRequest {
    pub cycle_due_at: i64,
    pub items: Vec<ReviewItemRequest>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DecisionRequest {
    /// "keep" or "revoke"
    pub decision: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OpenCycleResponse {
    pub cycle_id: i64,
    pub item_ids: Vec<i64>,
    pub shadow: ShadowBanner,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OverdueItem {
    pub item_id: i64,
    pub reviewer_id: i64,
    pub due_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OverdueResponse {
    pub items: Vec<OverdueItem>,
    pub shadow: ShadowBanner,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DecisionResponse {
    pub item_id: i64,
    pub decision: String,
    pub shadow: ShadowBanner,
}

fn map_error(e: AccessReviewError) -> ApiError {
    match e {
        AccessReviewError::NotFound => ApiError::NotFound,
        AccessReviewError::Unavailable => ApiError::Unavailable,
        AccessReviewError::NotAssignedReviewer => ApiError::Forbidden,
        AccessReviewError::Rule(err) => ApiError::Unprocessable(err.to_string()),
    }
}

fn parse_decision(s: &str) -> Option<Decision> {
    match s {
        "keep" => Some(Decision::Keep),
        "revoke" => Some(Decision::Revoke),
        _ => None,
    }
}

pub async fn open_cycle(
    Extension(state): Extension<AccessReviewState>,
    Extension(_ctx): Extension<AuthContext>,
    Json(body): Json<OpenCycleRequest>,
) -> Result<Json<OpenCycleResponse>, ApiError> {
    if body.items.is_empty() {
        return Err(ApiError::BadRequest(
            "a cycle needs at least one item".into(),
        ));
    }
    if body
        .items
        .iter()
        .any(|i| i.subject_id <= 0 || i.reviewer_id <= 0)
    {
        return Err(ApiError::BadRequest("account ids must be positive".into()));
    }
    let items: Vec<(Grant, i64, i64)> = body
        .items
        .into_iter()
        .map(|i| {
            (
                Grant {
                    id: String::new(),
                    subject: i.subject_id.to_string(),
                    role: i.role,
                    scope: i.scope,
                },
                i.reviewer_id,
                i.due_at,
            )
        })
        .collect();
    let (cycle_id, item_ids) = state
        .store
        .open_cycle(body.cycle_due_at, &items)
        .await
        .map_err(map_error)?;
    Ok(Json(OpenCycleResponse {
        cycle_id,
        item_ids,
        shadow: shadow_banner_typed(),
    }))
}

pub async fn decide(
    Extension(state): Extension<AccessReviewState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<DecisionRequest>,
) -> Result<Json<DecisionResponse>, ApiError> {
    let decision = parse_decision(&body.decision)
        .ok_or_else(|| ApiError::BadRequest("decision must be keep or revoke".into()))?;
    state
        .store
        .record_decision(id, ctx.account_id, decision, state.clock.now_unix())
        .await
        .map_err(map_error)?;
    Ok(Json(DecisionResponse {
        item_id: id,
        decision: body.decision,
        shadow: shadow_banner_typed(),
    }))
}

pub async fn overdue(
    Extension(state): Extension<AccessReviewState>,
    Extension(_ctx): Extension<AuthContext>,
) -> Result<Json<OverdueResponse>, ApiError> {
    let rows = state
        .store
        .overdue_items(state.clock.now_unix())
        .await
        .map_err(map_error)?;
    Ok(Json(OverdueResponse {
        items: rows
            .into_iter()
            .map(|(item_id, reviewer_id, due_at)| OverdueItem {
                item_id,
                reviewer_id,
                due_at,
            })
            .collect(),
        shadow: shadow_banner_typed(),
    }))
}
