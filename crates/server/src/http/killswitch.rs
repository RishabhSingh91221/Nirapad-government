//! Kill switch HTTP handlers (v8 3.16 and 10.2). Engaging and lifting are sensitive: the route
//! policy requires a fresh passkey, and the rules refuse self-lift. Stops are listed, never removed.

use std::sync::Arc;

use axum::{extract::Path, Extension, Json};
use nirapad_domain::killswitch::{KillSwitchError, StopScope};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::authz::enforce::AuthContext;
use crate::clock::Clock;
use crate::error::ApiError;
use crate::http::{shadow_banner_typed, ShadowBanner};
use crate::killswitch::pg::{KillStoreError, PgKillSwitchStore};

#[derive(Clone)]
pub struct KillSwitchState {
    pub store: Arc<PgKillSwitchStore>,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct EngageRequest {
    /// global, component, dataset, unit or device
    pub scope: String,
    pub component: Option<String>,
    pub id: Option<i64>,
    pub reason: String,
}

fn map_error(e: KillStoreError) -> ApiError {
    match e {
        KillStoreError::Unavailable => ApiError::Unavailable,
        KillStoreError::Rule(KillSwitchError::NotFound(_)) => ApiError::NotFound,
        KillStoreError::Rule(KillSwitchError::SelfLift) => ApiError::Forbidden,
        KillStoreError::Rule(KillSwitchError::InvalidActor) => {
            ApiError::BadRequest("actor id must be positive".into())
        }
        KillStoreError::Rule(other) => ApiError::Unprocessable(other.to_string()),
    }
}

fn scope_from(body: &EngageRequest) -> Result<StopScope, ApiError> {
    let need_id = || {
        body.id
            .ok_or_else(|| ApiError::BadRequest("id is required for this scope".into()))
    };
    match body.scope.as_str() {
        "global" => Ok(StopScope::Global),
        "component" => body
            .component
            .clone()
            .filter(|c| !c.trim().is_empty())
            .map(StopScope::Component)
            .ok_or_else(|| ApiError::BadRequest("component is required for this scope".into())),
        "dataset" => Ok(StopScope::Dataset(need_id()?)),
        "unit" => Ok(StopScope::Unit(need_id()?)),
        "device" => Ok(StopScope::Device(need_id()?)),
        _ => Err(ApiError::BadRequest(
            "scope must be global, component, dataset, unit or device".into(),
        )),
    }
}

/// One scoped stop as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KillStopView {
    pub id: i64,
    pub scope: String,
    pub reason: String,
    pub engaged_by: i64,
    pub engaged_at: i64,
    pub lifted_by: Option<i64>,
    pub lifted_at: Option<i64>,
    pub active: bool,
}

/// Response of GET /v1/killswitch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KillStopsResponse {
    pub stops: Vec<KillStopView>,
    pub shadow: ShadowBanner,
}

/// Response of POST /v1/killswitch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EngageResponse {
    pub id: i64,
    pub shadow: ShadowBanner,
}

/// Response of POST /v1/killswitch/:id/lift.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LiftResponse {
    pub id: i64,
    pub lifted: bool,
    pub shadow: ShadowBanner,
}

pub async fn list(
    Extension(state): Extension<KillSwitchState>,
) -> Result<Json<KillStopsResponse>, ApiError> {
    let stops = state.store.stops().await.map_err(map_error)?;
    let view: Vec<KillStopView> = stops
        .iter()
        .map(|s| KillStopView {
            id: s.id,
            scope: format!("{:?}", s.scope),
            reason: s.reason.clone(),
            engaged_by: s.engaged_by,
            engaged_at: s.engaged_at,
            lifted_by: s.lifted_by,
            lifted_at: s.lifted_at,
            active: s.is_active(),
        })
        .collect();
    Ok(Json(KillStopsResponse {
        stops: view,
        shadow: shadow_banner_typed(),
    }))
}

pub async fn engage(
    Extension(state): Extension<KillSwitchState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<EngageRequest>,
) -> Result<Json<EngageResponse>, ApiError> {
    let scope = scope_from(&body)?;
    let id = state
        .store
        .engage(scope, ctx.account_id, &body.reason, state.clock.now_unix())
        .await
        .map_err(map_error)?;
    Ok(Json(EngageResponse {
        id,
        shadow: shadow_banner_typed(),
    }))
}

pub async fn lift(
    Extension(state): Extension<KillSwitchState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<LiftResponse>, ApiError> {
    state
        .store
        .lift(id, ctx.account_id, state.clock.now_unix())
        .await
        .map_err(map_error)?;
    Ok(Json(LiftResponse {
        id,
        lifted: true,
        shadow: shadow_banner_typed(),
    }))
}
