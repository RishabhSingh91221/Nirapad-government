use axum::Json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::audit::store::AuditStore;
use crate::authz::enforce::AuthContext;
use crate::error::ApiError;
use crate::http::shadow_banner;

async fn log_audit_access(
    state: &AuditHttpState,
    ctx: &AuthContext,
    request_id: &crate::middleware::request_id::RequestId,
    action: &str,
) -> Result<(), ApiError> {
    let occurred_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| ApiError::Unavailable)?
        .as_secs() as i64;
    state
        .store
        .append(
            &format!("account:{}", ctx.account_id),
            action,
            r#"{"kind":"audit_access"}"#,
            &request_id.0,
            occurred_at,
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(())
}

#[derive(Clone)]
pub struct AuditHttpState {
    pub store: Arc<dyn AuditStore>,
    pub pg: Arc<crate::audit::pg::PgAuditStore>,
    pub db: crate::db::Db,
}

#[derive(Debug, Deserialize)]
pub struct AppendRequest {
    pub actor: String,
    pub action: String,
    pub detail: String,
    pub correlation_id: String,
    pub occurred_at_unix: i64,
}

#[derive(Debug, Serialize)]
pub struct AppendResponse {
    pub seq: u64,
    pub hash: String,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct VerifyResponse {
    pub valid: bool,
    pub length: usize,
    pub shadow: serde_json::Value,
}

#[derive(Debug, serde::Deserialize)]
pub struct AuditSearchQuery {
    pub actor: Option<String>,
    pub action: Option<String>,
    pub correlation_id: Option<String>,
    pub from_unix: Option<i64>,
    pub to_unix: Option<i64>,
    #[serde(default = "audit_limit")]
    pub limit: i64,
}

fn audit_limit() -> i64 {
    100
}

#[derive(Debug, serde::Serialize)]
pub struct AuditSearchResponse {
    pub records: Vec<AuditSearchRecord>,
}

#[derive(Debug, serde::Serialize)]
pub struct AuditSearchRecord {
    pub seq: u64,
    pub prev_hash: String,
    pub actor: String,
    pub action: String,
    pub detail: String,
    pub correlation_id: String,
    pub occurred_at_unix: i64,
    pub hash: String,
}

#[derive(Debug, serde::Serialize)]
pub struct AuditEvidenceBundle {
    pub format: &'static str,
    pub checked_range: (u64, u64),
    pub records: Vec<AuditSearchRecord>,
    pub checkpoint: serde_json::Value,
    pub verifier_instructions: &'static str,
    pub integrity: &'static str,
}

#[derive(Debug, Deserialize)]
pub struct LegalHoldRequest {
    pub matter: String,
    pub from_seq: i64,
    pub to_seq: i64,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct LegalHoldResponse {
    pub id: i64,
    pub status: &'static str,
    pub shadow: serde_json::Value,
}

pub async fn append_event(
    axum::Extension(state): axum::Extension<AuditHttpState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Json(body): Json<AppendRequest>,
) -> Result<Json<AppendResponse>, ApiError> {
    // The actor is the authenticated caller, never a name supplied in the body.
    let actor = format!("account:{}", ctx.account_id);
    let rec = state
        .store
        .append(
            &actor,
            &body.action,
            &body.detail,
            &body.correlation_id,
            body.occurred_at_unix,
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(AppendResponse {
        seq: rec.event.seq,
        hash: rec.hash,
        shadow: shadow_banner(),
    }))
}

pub async fn verify_chain(
    axum::Extension(state): axum::Extension<AuditHttpState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    axum::Extension(request_id): axum::Extension<crate::middleware::request_id::RequestId>,
) -> Result<Json<VerifyResponse>, ApiError> {
    log_audit_access(&state, &ctx, &request_id, "audit.access.verify").await?;
    let valid = state.store.verify().await.is_ok();
    let length = state.store.len().await.map_err(|_| ApiError::Unavailable)?;
    Ok(Json(VerifyResponse {
        valid,
        length,
        shadow: shadow_banner(),
    }))
}

pub async fn search(
    axum::Extension(state): axum::Extension<AuditHttpState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    axum::Extension(request_id): axum::Extension<crate::middleware::request_id::RequestId>,
    axum::extract::Query(q): axum::extract::Query<AuditSearchQuery>,
) -> Result<Json<AuditSearchResponse>, ApiError> {
    log_audit_access(&state, &ctx, &request_id, "audit.access.search").await?;
    let records = state
        .pg
        .search(
            q.actor.as_deref(),
            q.action.as_deref(),
            q.correlation_id.as_deref(),
            q.from_unix,
            q.to_unix,
            q.limit,
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    let records = records
        .into_iter()
        .map(|record| AuditSearchRecord {
            seq: record.event.seq,
            prev_hash: record.event.prev_hash,
            actor: record.event.actor,
            action: record.event.action,
            detail: record.event.detail,
            correlation_id: record.event.correlation_id,
            occurred_at_unix: record.event.occurred_at_unix,
            hash: record.hash,
        })
        .collect();
    Ok(Json(AuditSearchResponse { records }))
}

pub async fn export_evidence(
    axum::Extension(state): axum::Extension<AuditHttpState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    axum::Extension(request_id): axum::Extension<crate::middleware::request_id::RequestId>,
) -> Result<Json<AuditEvidenceBundle>, ApiError> {
    log_audit_access(&state, &ctx, &request_id, "audit.access.export").await?;
    let records = state
        .pg
        .all_records()
        .await
        .map_err(|_| ApiError::Unavailable)?;
    if records.is_empty() {
        return Err(ApiError::BadRequest("audit chain is empty".into()));
    }
    nirapad_audit_core::verify_chain(&records).map_err(|_| ApiError::Unavailable)?;
    let first = records.first().map(|r| r.event.seq).unwrap_or(1);
    let last = records.last().map(|r| r.event.seq).unwrap_or(first);
    let head = records.last().map(|r| r.hash.as_str()).unwrap_or("");
    let secret = std::env::var("AUDIT_CHECKPOINT_SECRET").map_err(|_| ApiError::Unavailable)?;
    let checkpoint = nirapad_audit_core::checkpoint::sign_checkpoint(last, head, secret.as_bytes());
    let records = records
        .into_iter()
        .map(|record| AuditSearchRecord {
            seq: record.event.seq,
            prev_hash: record.event.prev_hash,
            actor: record.event.actor,
            action: record.event.action,
            detail: record.event.detail,
            correlation_id: record.event.correlation_id,
            occurred_at_unix: record.event.occurred_at_unix,
            hash: record.hash,
        })
        .collect();
    Ok(Json(AuditEvidenceBundle {
        format: "nirapad-audit-evidence-v1",
        checked_range: (first, last),
        records,
        checkpoint: serde_json::json!({
            "last_id": checkpoint.last_id,
            "chain_head": checkpoint.chain_head,
            "signature": hex::encode(checkpoint.signature),
        }),
        verifier_instructions:
            "Verify canonical chain hashes and checkpoint signature independently; never trust a re-exported chain without its signature.",
        integrity: "signed-chain-checkpoint",
    }))
}

pub async fn place_hold(
    axum::Extension(state): axum::Extension<AuditHttpState>,
    axum::Extension(ctx): axum::Extension<AuthContext>,
    Json(body): Json<LegalHoldRequest>,
) -> Result<Json<LegalHoldResponse>, ApiError> {
    if !(3..=256).contains(&body.matter.len())
        || !(3..=1000).contains(&body.reason.len())
        || body.from_seq <= 0
        || body.to_seq < body.from_seq
    {
        return Err(ApiError::BadRequest("invalid audit legal hold".into()));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| ApiError::Unavailable)?
        .as_secs() as i64;
    let c = state.db.get().await.map_err(|_| ApiError::Unavailable)?;
    let row = c
        .query_one(
            "INSERT INTO audit_legal_holds
             (matter, from_seq, to_seq, reason, placed_by, placed_at)
             VALUES ($1,$2,$3,$4,$5,$6) RETURNING id",
            &[
                &body.matter,
                &body.from_seq,
                &body.to_seq,
                &body.reason,
                &ctx.account_id,
                &now,
            ],
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(LegalHoldResponse {
        id: row.get(0),
        status: "active",
        shadow: shadow_banner(),
    }))
}
