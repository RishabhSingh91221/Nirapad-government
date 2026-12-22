use axum::{extract::Path, Json};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::authz::rbac::Role;
use crate::error::ApiError;
use crate::geo::model::{Unit, UnitLevel};
use crate::geo::scope_guard::{ensure_in_scope, ScopeGuardError};
use crate::geo::store::GeoStore;

#[derive(Clone)]
pub struct GeoState {
    pub store: Arc<dyn GeoStore>,
}

#[derive(Debug, Deserialize)]
pub struct CreateUnitRequest {
    pub code: String,
    pub name_en: String,
    #[serde(default)]
    pub name_hi: String,
    pub level: String,
    pub parent_id: Option<i64>,
    #[serde(default)]
    pub valid_from_day: i32,
    #[serde(default)]
    pub valid_to_day: Option<i32>,
}

#[derive(Debug, Serialize)]
pub struct UnitResponse {
    pub id: i64,
    pub code: String,
    pub name_en: String,
    pub name_hi: String,
    pub level: String,
    pub parent_id: Option<i64>,
    pub valid_from_day: i32,
    pub valid_to_day: Option<i32>,
}

fn to_response(u: &Unit) -> UnitResponse {
    UnitResponse {
        id: u.id,
        code: u.code.clone(),
        name_en: u.name_en.clone(),
        name_hi: u.name_hi.clone(),
        level: format!("{:?}", u.level).to_ascii_lowercase(),
        parent_id: u.parent_id,
        valid_from_day: u.valid_from,
        valid_to_day: u.valid_to,
    }
}

pub async fn create_unit(
    axum::Extension(state): axum::Extension<GeoState>,
    Json(body): Json<CreateUnitRequest>,
) -> Result<Json<UnitResponse>, ApiError> {
    let level =
        UnitLevel::parse(&body.level).ok_or(ApiError::BadRequest("invalid level".into()))?;
    let unit = Unit {
        id: 0,
        code: body.code,
        name_en: body.name_en,
        name_hi: body.name_hi,
        level,
        parent_id: body.parent_id,
        valid_from: body.valid_from_day,
        valid_to: body.valid_to_day,
    };
    let created = state.store.create_unit(unit).await.map_err(|e| match e {
        crate::geo::GeoError::DuplicateCode
        | crate::geo::GeoError::Cycle
        | crate::geo::GeoError::DepthExceeded => ApiError::Conflict,
        crate::geo::GeoError::NotFound => ApiError::BadRequest("parent not found".into()),
        crate::geo::GeoError::InvalidLevel => ApiError::BadRequest("invalid level".into()),
        crate::geo::GeoError::InvalidPeriod => ApiError::BadRequest("invalid validity period".into()),
        crate::geo::GeoError::ParentPeriodMismatch => {
            ApiError::BadRequest("validity period is outside the parent period".into())
        }
        crate::geo::GeoError::Unavailable => ApiError::Unavailable,
    })?;
    Ok(Json(to_response(&created)))
}

/// Reads one unit. Administrators manage geography and read any unit. Everyone else reads only
/// units inside their assigned scope. A unit outside scope is refused the same way whether or
/// not it exists, so the route does not reveal which identifiers exist.
pub async fn get_unit(
    axum::Extension(state): axum::Extension<GeoState>,
    axum::Extension(ctx): axum::Extension<crate::authz::enforce::AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<UnitResponse>, ApiError> {
    if !ctx.roles.contains(&Role::Admin) {
        ensure_in_scope(&*state.store, ctx.account_id, id)
            .await
            .map_err(|e| match e {
                ScopeGuardError::Outside => ApiError::Forbidden,
                ScopeGuardError::Unavailable => ApiError::Unavailable,
            })?;
    }
    let unit = state.store.get_unit(id).await.map_err(|e| match e {
        crate::geo::GeoError::Unavailable => ApiError::Unavailable,
        _ => ApiError::NotFound,
    })?;
    Ok(Json(to_response(&unit)))
}
