//! Change request HTTP handlers (NIYANTRAN, v8 3.16). The two-person rule, the requester's exclusion
//! and the lifecycle are enforced by the domain rules; the routes only translate.
//! Step-up for sensitive actions comes from the route policy table, not from these handlers.

use std::sync::Arc;

use axum::{extract::Path, Extension, Json};
use nirapad_domain::change::{ChangeError, ChangeRequest, RiskClass};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::authz::enforce::AuthContext;
use crate::change::pg::{risk_label, state_label, ChangeStoreError, Command, PgChangeStore};
use crate::clock::Clock;
use crate::error::ApiError;
use crate::http::{shadow_banner_typed, ShadowBanner};

#[derive(Clone)]
pub struct ChangeHttpState {
    pub store: Arc<PgChangeStore>,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ProposeRequest {
    pub risk: String,
    /// Days the proposal may wait for approval and apply. Defaults to 7.
    pub window_days: Option<i64>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ScheduleRequest {
    pub at: i64,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct VerifyRequest {
    pub ok: bool,
}

fn parse_risk(s: &str) -> Option<RiskClass> {
    match s {
        "low" => Some(RiskClass::Low),
        "standard" => Some(RiskClass::Standard),
        "high" => Some(RiskClass::High),
        _ => None,
    }
}

fn map_error(e: ChangeStoreError) -> ApiError {
    match e {
        ChangeStoreError::NotFound => ApiError::NotFound,
        ChangeStoreError::Unavailable => ApiError::Unavailable,
        ChangeStoreError::Rule(ChangeError::RequesterCannotApprove) => ApiError::Forbidden,
        ChangeStoreError::Rule(ChangeError::InvalidActor) => {
            ApiError::BadRequest("actor id must be positive".into())
        }
        ChangeStoreError::Rule(other) => ApiError::Unprocessable(other.to_string()),
    }
}

/// One lifecycle step in a change's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChangeHistoryView {
    pub state: String,
    pub actor: i64,
    pub at: i64,
}

/// A change request as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChangeView {
    pub id: i64,
    pub requester: i64,
    pub risk: String,
    pub state: String,
    pub approvers: Vec<i64>,
    pub expires_at: i64,
    pub scheduled_at: Option<i64>,
    pub last_verify_ok: Option<bool>,
    pub history: Vec<ChangeHistoryView>,
}

fn view(req: &ChangeRequest) -> ChangeView {
    ChangeView {
        id: req.id,
        requester: req.requester,
        risk: risk_label(req.risk).to_string(),
        state: state_label(req.state).to_string(),
        approvers: req.approvers.clone(),
        expires_at: req.expires_at,
        scheduled_at: req.scheduled_at,
        last_verify_ok: req.last_verify_ok,
        history: req
            .history
            .iter()
            .map(|h| ChangeHistoryView {
                state: state_label(h.state).to_string(),
                actor: h.actor,
                at: h.at,
            })
            .collect(),
    }
}

/// Response of GET and of every lifecycle action on a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChangeResponse {
    pub change: ChangeView,
    pub shadow: ShadowBanner,
}

/// Response of POST /v1/changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProposeResponse {
    pub id: i64,
    pub shadow: ShadowBanner,
}

pub async fn propose(
    Extension(state): Extension<ChangeHttpState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<ProposeRequest>,
) -> Result<Json<ProposeResponse>, ApiError> {
    let risk = parse_risk(&body.risk)
        .ok_or_else(|| ApiError::BadRequest("risk must be low, standard or high".into()))?;
    let window_days = body.window_days.unwrap_or(7);
    if !(1..=90).contains(&window_days) {
        return Err(ApiError::BadRequest(
            "window_days must be between 1 and 90".into(),
        ));
    }
    let id = state
        .store
        .propose(
            ctx.account_id,
            risk,
            state.clock.now_unix(),
            window_days * 86_400,
        )
        .await
        .map_err(map_error)?;
    Ok(Json(ProposeResponse {
        id,
        shadow: shadow_banner_typed(),
    }))
}

pub async fn get(
    Extension(state): Extension<ChangeHttpState>,
    Path(id): Path<i64>,
) -> Result<Json<ChangeResponse>, ApiError> {
    let req = state.store.get(id).await.map_err(map_error)?;
    Ok(Json(ChangeResponse {
        change: view(&req),
        shadow: shadow_banner_typed(),
    }))
}

async fn act(
    state: &ChangeHttpState,
    ctx: &AuthContext,
    id: i64,
    cmd: Command,
) -> Result<Json<ChangeResponse>, ApiError> {
    let req = state
        .store
        .act(id, ctx.account_id, cmd, state.clock.now_unix())
        .await
        .map_err(map_error)?;
    Ok(Json(ChangeResponse {
        change: view(&req),
        shadow: shadow_banner_typed(),
    }))
}

pub async fn approve(
    Extension(state): Extension<ChangeHttpState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<ChangeResponse>, ApiError> {
    act(&state, &ctx, id, Command::Approve).await
}

pub async fn reject(
    Extension(state): Extension<ChangeHttpState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<ChangeResponse>, ApiError> {
    act(&state, &ctx, id, Command::Reject).await
}

pub async fn schedule(
    Extension(state): Extension<ChangeHttpState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<ScheduleRequest>,
) -> Result<Json<ChangeResponse>, ApiError> {
    act(&state, &ctx, id, Command::Schedule(body.at)).await
}

pub async fn apply(
    Extension(state): Extension<ChangeHttpState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<ChangeResponse>, ApiError> {
    act(&state, &ctx, id, Command::Apply).await
}

pub async fn verify(
    Extension(state): Extension<ChangeHttpState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<VerifyRequest>,
) -> Result<Json<ChangeResponse>, ApiError> {
    act(&state, &ctx, id, Command::Verify(body.ok)).await
}

pub async fn rollback(
    Extension(state): Extension<ChangeHttpState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<ChangeResponse>, ApiError> {
    act(&state, &ctx, id, Command::Rollback).await
}
