//! Field task HTTP handlers.

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::authz::enforce::AuthContext;
use crate::error::ApiError;
use crate::field_tasks::{
    pg::{CreateTaskParams, EvidenceParams, PgFieldTaskStore},
    Conflict, Evidence, Task, TaskError,
};
use crate::http::shadow_banner;
use std::sync::Arc;

#[derive(Clone)]
pub struct FieldTaskState {
    pub store: Arc<PgFieldTaskStore>,
}

#[derive(Debug, Deserialize)]
pub struct CreateTaskRequest {
    pub unit_id: i64,
    pub assignee_id: i64,
    pub supervisor_id: i64,
    pub title: String,
    #[serde(default)]
    pub instructions: String,
    #[serde(default = "normal_priority")]
    pub priority: String,
    pub schema_version: i64,
    #[serde(default)]
    pub evidence_required: bool,
    pub due_at: Option<i64>,
}

fn normal_priority() -> String {
    "normal".to_string()
}

#[derive(Debug, Deserialize)]
pub struct TaskActionRequest {
    pub action: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct TaskResponse {
    pub task: Task,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct TaskListResponse {
    pub tasks: Vec<Task>,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub struct ConflictRequest {
    pub task_id: i64,
    pub local_revision: String,
    pub server_revision: String,
    pub payload: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub struct ResolveConflictRequest {
    pub resolution: String,
}

#[derive(Debug, Deserialize)]
pub struct EvidenceRequest {
    pub task_id: Option<i64>,
    pub observation_id: Option<i64>,
    pub device_id: i64,
    pub content_type: String,
    pub byte_size: i64,
    pub content_sha256: String,
    pub capture_time: i64,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub accuracy_m: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct ConflictResponse {
    pub conflict: Conflict,
    pub shadow: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct EvidenceResponse {
    pub evidence: Evidence,
    pub shadow: serde_json::Value,
}

fn map_error(error: TaskError) -> ApiError {
    match error {
        TaskError::Invalid | TaskError::Transition => ApiError::BadRequest(error.to_string()),
        TaskError::NotFound => ApiError::NotFound,
        TaskError::Unavailable => ApiError::Unavailable,
    }
}

pub async fn create(
    Extension(state): Extension<FieldTaskState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<CreateTaskRequest>,
) -> Result<Json<TaskResponse>, ApiError> {
    let task = state
        .store
        .create(CreateTaskParams {
            unit_id: body.unit_id,
            assignee_id: body.assignee_id,
            supervisor_id: body.supervisor_id,
            title: body.title,
            instructions: body.instructions,
            priority: body.priority,
            schema_version: body.schema_version,
            evidence_required: body.evidence_required,
            due_at: body.due_at,
            created_by: ctx.account_id,
        })
        .await
        .map_err(map_error)?;
    Ok(Json(TaskResponse {
        task,
        shadow: shadow_banner(),
    }))
}

pub async fn list(
    Extension(state): Extension<FieldTaskState>,
    Extension(ctx): Extension<AuthContext>,
) -> Result<Json<TaskListResponse>, ApiError> {
    let tasks = state
        .store
        .list_for(ctx.account_id)
        .await
        .map_err(map_error)?;
    Ok(Json(TaskListResponse {
        tasks,
        shadow: shadow_banner(),
    }))
}

pub async fn action(
    Extension(state): Extension<FieldTaskState>,
    Extension(ctx): Extension<AuthContext>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    Json(body): Json<TaskActionRequest>,
) -> Result<Json<TaskResponse>, ApiError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let task = state
        .store
        .set_status(id, ctx.account_id, &body.action, now, &body.reason)
        .await
        .map_err(map_error)?;
    Ok(Json(TaskResponse {
        task,
        shadow: shadow_banner(),
    }))
}

pub async fn open_conflict(
    Extension(state): Extension<FieldTaskState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<ConflictRequest>,
) -> Result<Json<ConflictResponse>, ApiError> {
    let conflict = state
        .store
        .open_conflict(
            body.task_id,
            ctx.account_id,
            &body.local_revision,
            &body.server_revision,
            body.payload,
        )
        .await
        .map_err(map_error)?;
    Ok(Json(ConflictResponse {
        conflict,
        shadow: shadow_banner(),
    }))
}

pub async fn resolve_conflict(
    Extension(state): Extension<FieldTaskState>,
    Extension(ctx): Extension<AuthContext>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    Json(body): Json<ResolveConflictRequest>,
) -> Result<Json<ConflictResponse>, ApiError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let conflict = state
        .store
        .resolve_conflict(id, ctx.account_id, &body.resolution, now)
        .await
        .map_err(map_error)?;
    Ok(Json(ConflictResponse {
        conflict,
        shadow: shadow_banner(),
    }))
}

pub async fn record_evidence(
    Extension(state): Extension<FieldTaskState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<EvidenceRequest>,
) -> Result<Json<EvidenceResponse>, ApiError> {
    let evidence = state
        .store
        .record_evidence(EvidenceParams {
            task_id: body.task_id,
            observation_id: body.observation_id,
            device_id: body.device_id,
            uploader_id: ctx.account_id,
            content_type: body.content_type,
            byte_size: body.byte_size,
            sha256: body.content_sha256,
            capture_time: body.capture_time,
            latitude: body.latitude,
            longitude: body.longitude,
            accuracy_m: body.accuracy_m,
        })
        .await
        .map_err(map_error)?;
    Ok(Json(EvidenceResponse {
        evidence,
        shadow: shadow_banner(),
    }))
}
