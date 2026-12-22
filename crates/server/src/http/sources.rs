//! Acquisition source HTTP handlers (v8 ingest). Health is derived on read, never stored.

use std::sync::Arc;

use axum::{extract::Path, Extension, Json};
use nirapad_domain::source::Outcome;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::authz::enforce::AuthContext;
use crate::clock::Clock;
use crate::error::ApiError;
use crate::http::{shadow_banner_typed, ShadowBanner};
use crate::sources::pg::{PgSourceStore, SourceRecord, SourceStoreError};

#[derive(Clone)]
pub struct SourcesState {
    pub store: Arc<PgSourceStore>,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct RegisterBody {
    pub code: String,
    pub kind: String,
    pub stale_after_secs: i64,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct OutcomeBody {
    /// `success` or `failure`
    pub outcome: String,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct LicenseReviewBody {
    pub dataset_code: String,
    pub license_ref: String,
    pub evidence_ref: String,
    /// `approved` or `revoked`
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LicenseReviewView {
    pub id: i64,
    pub source_id: i64,
    pub dataset_code: String,
    pub license_ref: String,
    pub evidence_ref: String,
    pub status: String,
    pub reviewed_by: i64,
    pub reviewed_at: i64,
}

/// One acquisition source with its health derived on read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SourceView {
    pub id: i64,
    pub code: String,
    pub kind: String,
    pub registered_at: i64,
    pub stale_after_secs: i64,
    pub consecutive_failures: u32,
    pub last_success_at: Option<i64>,
    pub last_report_at: Option<i64>,
    /// never_reported, healthy, stale or failing
    pub health: String,
}

/// Response of GET /v1/sources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SourcesResponse {
    pub sources: Vec<SourceView>,
    pub shadow: ShadowBanner,
}

fn view(r: &SourceRecord) -> SourceView {
    use nirapad_domain::source::Health;
    SourceView {
        id: r.id,
        code: r.code.clone(),
        kind: r.kind.clone(),
        registered_at: r.registered_at,
        stale_after_secs: r.state.stale_after_secs,
        consecutive_failures: r.state.consecutive_failures,
        last_success_at: r.state.last_success_at,
        last_report_at: r.state.last_report_at,
        health: match r.health {
            Health::NeverReported => "never_reported",
            Health::Healthy => "healthy",
            Health::Stale => "stale",
            Health::Failing => "failing",
        }
        .to_string(),
    }
}

fn map_error(e: SourceStoreError) -> ApiError {
    match e {
        SourceStoreError::Rule(err) => ApiError::Unprocessable(err.to_string()),
        SourceStoreError::BadKind => ApiError::BadRequest("source kind is not recognised".into()),
        SourceStoreError::BadLicense => ApiError::BadRequest("invalid license review".into()),
        SourceStoreError::NotFound => ApiError::NotFound,
        SourceStoreError::Duplicate => ApiError::Conflict,
        SourceStoreError::Conflict => ApiError::Conflict,
        SourceStoreError::Unavailable => ApiError::Unavailable,
    }
}

pub async fn review_license(
    Extension(state): Extension<SourcesState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<LicenseReviewBody>,
) -> Result<Json<LicenseReviewView>, ApiError> {
    let record = state
        .store
        .review_license(
            id,
            &body.dataset_code,
            &body.license_ref,
            &body.evidence_ref,
            &body.status,
            ctx.account_id,
            state.clock.now_unix(),
        )
        .await
        .map_err(map_error)?;
    Ok(Json(LicenseReviewView {
        id: record.id,
        source_id: record.source_id,
        dataset_code: record.dataset_code,
        license_ref: record.license_ref,
        evidence_ref: record.evidence_ref,
        status: record.status,
        reviewed_by: record.reviewed_by,
        reviewed_at: record.reviewed_at,
    }))
}

pub async fn list(
    Extension(state): Extension<SourcesState>,
) -> Result<Json<SourcesResponse>, ApiError> {
    let now = state.clock.now_unix();
    let rows = state.store.list(now).await.map_err(map_error)?;
    let items: Vec<SourceView> = rows.iter().map(view).collect();
    Ok(Json(SourcesResponse {
        sources: items,
        shadow: shadow_banner_typed(),
    }))
}

pub async fn register(
    Extension(state): Extension<SourcesState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<RegisterBody>,
) -> Result<Json<SourceView>, ApiError> {
    let now = state.clock.now_unix();
    let rec = state
        .store
        .register(
            &body.code,
            &body.kind,
            body.stale_after_secs,
            ctx.account_id,
            now,
        )
        .await
        .map_err(map_error)?;
    Ok(Json(view(&rec)))
}

pub async fn report(
    Extension(state): Extension<SourcesState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
    Json(body): Json<OutcomeBody>,
) -> Result<Json<SourceView>, ApiError> {
    let outcome = match body.outcome.as_str() {
        "success" => Outcome::Success,
        "failure" => Outcome::Failure,
        _ => {
            return Err(ApiError::BadRequest(
                "outcome must be success or failure".into(),
            ))
        }
    };
    if body.detail.chars().count() > 500 {
        return Err(ApiError::BadRequest(
            "detail is longer than 500 characters".into(),
        ));
    }
    let now = state.clock.now_unix();
    let rec = state
        .store
        .report(id, outcome, ctx.account_id, &body.detail, now)
        .await
        .map_err(map_error)?;
    Ok(Json(view(&rec)))
}
