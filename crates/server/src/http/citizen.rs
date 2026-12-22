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
    pub db: crate::db::Db,
}

#[derive(Debug, Clone, Serialize)]
pub struct PublicAdvisory {
    pub id: i64,
    pub unit_id: i64,
    pub level: String,
    pub title_en: String,
    pub title_hi: String,
    pub body_en: String,
    pub body_hi: String,
    pub issuing_authority: String,
    pub issued_at: i64,
    pub valid_from: i64,
    pub valid_until: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PublicService {
    pub id: i64,
    pub unit_id: Option<i64>,
    pub name_en: String,
    pub name_hi: String,
    pub category: String,
    pub status: String,
    pub hours: String,
    pub caveat: String,
    pub source_version: String,
    pub updated_at: i64,
}

#[derive(Debug, Serialize)]
pub struct PublicCitizenResponse<T> {
    pub items: Vec<T>,
}

#[derive(Debug, Deserialize, Default)]
pub struct PublicQuery {
    pub unit_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct PublicServiceCreateRequest {
    pub unit_id: Option<i64>,
    pub name_en: String,
    pub name_hi: String,
    pub category: String,
    pub status: String,
    #[serde(default)]
    pub hours: String,
    #[serde(default)]
    pub eligibility_caveat: String,
    pub source_version: String,
}

#[derive(Debug, Serialize)]
pub struct PublicServiceCreateResponse {
    pub id: i64,
    pub status: &'static str,
}

pub async fn public_advisories(
    axum::Extension(state): axum::Extension<CitizenHttpState>,
    axum::extract::Query(query): axum::extract::Query<PublicQuery>,
) -> Result<Json<PublicCitizenResponse<PublicAdvisory>>, ApiError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let c = state.db.get().await.map_err(|_| ApiError::Unavailable)?;
    let rows = if let Some(unit_id) = query.unit_id {
        c.query(
            "SELECT id, unit_id, level, title_en, title_hi, body_en, body_hi,
                    issuing_authority, issued_at, valid_from, valid_until
               FROM public_advisories
              WHERE withdrawn_at IS NULL
                AND valid_from <= $1 AND valid_until >= $1
                AND unit_id = $2
              ORDER BY valid_until DESC, issued_at DESC",
            &[&now, &unit_id],
        )
        .await
    } else {
        c.query(
            "SELECT id, unit_id, level, title_en, title_hi, body_en, body_hi,
                    issuing_authority, issued_at, valid_from, valid_until
               FROM public_advisories
              WHERE withdrawn_at IS NULL
                AND valid_from <= $1 AND valid_until >= $1
              ORDER BY valid_until DESC, issued_at DESC",
            &[&now],
        )
        .await
    }
    .map_err(|_| ApiError::Unavailable)?;
    let items = rows
        .iter()
        .map(|row| PublicAdvisory {
            id: row.get(0),
            unit_id: row.get(1),
            level: row.get(2),
            title_en: row.get(3),
            title_hi: row.get(4),
            body_en: row.get(5),
            body_hi: row.get(6),
            issuing_authority: row.get(7),
            issued_at: row.get(8),
            valid_from: row.get(9),
            valid_until: row.get(10),
        })
        .collect();
    Ok(Json(PublicCitizenResponse { items }))
}

pub async fn public_services(
    axum::Extension(state): axum::Extension<CitizenHttpState>,
    axum::extract::Query(query): axum::extract::Query<PublicQuery>,
) -> Result<Json<PublicCitizenResponse<PublicService>>, ApiError> {
    let c = state.db.get().await.map_err(|_| ApiError::Unavailable)?;
    let rows = if let Some(unit_id) = query.unit_id {
        c.query(
            "SELECT id, unit_id, name_en, name_hi, category, status, hours,
                    eligibility_caveat, source_version, updated_at
               FROM public_services
              WHERE withdrawn_at IS NULL AND (unit_id IS NULL OR unit_id = $1)
              ORDER BY name_en",
            &[&unit_id],
        )
        .await
    } else {
        c.query(
            "SELECT id, unit_id, name_en, name_hi, category, status, hours,
                    eligibility_caveat, source_version, updated_at
               FROM public_services
              WHERE withdrawn_at IS NULL
              ORDER BY name_en",
            &[],
        )
        .await
    }
    .map_err(|_| ApiError::Unavailable)?;
    let items = rows
        .iter()
        .map(|row| PublicService {
            id: row.get(0),
            unit_id: row.get(1),
            name_en: row.get(2),
            name_hi: row.get(3),
            category: row.get(4),
            status: row.get(5),
            hours: row.get(6),
            caveat: row.get(7),
            source_version: row.get(8),
            updated_at: row.get(9),
        })
        .collect();
    Ok(Json(PublicCitizenResponse { items }))
}

pub async fn create_public_service(
    axum::Extension(state): axum::Extension<CitizenHttpState>,
    Json(body): Json<PublicServiceCreateRequest>,
) -> Result<Json<PublicServiceCreateResponse>, ApiError> {
    if body.name_en.trim().is_empty()
        || body.name_hi.trim().is_empty()
        || body.category.trim().is_empty()
        || !matches!(
            body.status.as_str(),
            "available" | "limited" | "closed" | "unknown"
        )
        || body.source_version.trim().is_empty()
    {
        return Err(ApiError::BadRequest("invalid public service".into()));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let c = state.db.get().await.map_err(|_| ApiError::Unavailable)?;
    let row = c
        .query_one(
            "INSERT INTO public_services
             (unit_id, name_en, name_hi, category, status, hours, eligibility_caveat,
              source_version, updated_at)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
             RETURNING id",
            &[
                &body.unit_id,
                &body.name_en,
                &body.name_hi,
                &body.category,
                &body.status,
                &body.hours,
                &body.eligibility_caveat,
                &body.source_version,
                &now,
            ],
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(PublicServiceCreateResponse {
        id: row.get(0),
        status: "recorded",
    }))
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
