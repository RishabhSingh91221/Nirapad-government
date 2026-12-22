//! PostgreSQL field task persistence.

use super::{Conflict, Evidence, Task, TaskError, TaskStatus};
use crate::db::Db;

pub struct PgFieldTaskStore {
    db: Db,
}

pub struct CreateTaskParams {
    pub unit_id: i64,
    pub assignee_id: i64,
    pub supervisor_id: i64,
    pub title: String,
    pub instructions: String,
    pub priority: String,
    pub schema_version: i64,
    pub evidence_required: bool,
    pub due_at: Option<i64>,
    pub created_by: i64,
}

pub struct EvidenceParams {
    pub task_id: Option<i64>,
    pub observation_id: Option<i64>,
    pub device_id: i64,
    pub uploader_id: i64,
    pub content_type: String,
    pub byte_size: i64,
    pub sha256: String,
    pub capture_time: i64,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub accuracy_m: Option<f64>,
}

impl PgFieldTaskStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn create(&self, params: CreateTaskParams) -> Result<Task, TaskError> {
        if params.title.len() < 3
            || params.title.len() > 160
            || !matches!(
                params.priority.as_str(),
                "low" | "normal" | "high" | "urgent"
            )
            || params.schema_version <= 0
        {
            return Err(TaskError::Invalid);
        }
        let c = self.db.get().await.map_err(|_| TaskError::Unavailable)?;
        let row = c
            .query_one(
                "INSERT INTO field_tasks
                 (unit_id, assignee_id, supervisor_id, title, instructions, priority,
                  schema_version, evidence_required, due_at, created_by)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
                 RETURNING id, unit_id, assignee_id, supervisor_id, title, instructions,
                           priority, status, schema_version, evidence_required, due_at",
                &[
                    &params.unit_id,
                    &params.assignee_id,
                    &params.supervisor_id,
                    &params.title,
                    &params.instructions,
                    &params.priority,
                    &params.schema_version,
                    &params.evidence_required,
                    &params.due_at,
                    &params.created_by,
                ],
            )
            .await
            .map_err(|_| TaskError::Unavailable)?;
        Ok(task_from_row(&row))
    }

    pub async fn list_for(&self, assignee_id: i64) -> Result<Vec<Task>, TaskError> {
        let c = self.db.get().await.map_err(|_| TaskError::Unavailable)?;
        let rows = c
            .query(
                "SELECT id, unit_id, assignee_id, supervisor_id, title, instructions,
                        priority, status, schema_version, evidence_required, due_at
                   FROM field_tasks
                  WHERE assignee_id = $1
                    AND status <> 'cancelled'
                  ORDER BY due_at NULLS LAST, id",
                &[&assignee_id],
            )
            .await
            .map_err(|_| TaskError::Unavailable)?;
        Ok(rows.iter().map(task_from_row).collect())
    }

    pub async fn set_status(
        &self,
        task_id: i64,
        actor_id: i64,
        action: &str,
        now: i64,
        reason: &str,
    ) -> Result<Task, TaskError> {
        let mut c = self.db.get().await.map_err(|_| TaskError::Unavailable)?;
        let tx = c.transaction().await.map_err(|_| TaskError::Unavailable)?;
        let row = tx
            .query_opt(
                "SELECT id, unit_id, assignee_id, supervisor_id, title, instructions,
                        priority, status, schema_version, evidence_required, due_at
                   FROM field_tasks WHERE id = $1 FOR UPDATE",
                &[&task_id],
            )
            .await
            .map_err(|_| TaskError::Unavailable)?
            .ok_or(TaskError::NotFound)?;
        let mut task = task_from_row(&row);
        let next = super::transition(task.status, action)?;
        task.status = next;
        let status = task_status_text(next);
        tx.execute(
            "UPDATE field_tasks SET status = $2,
                    accepted_at = CASE WHEN $3 = 'accept' THEN $4 ELSE accepted_at END,
                    submitted_at = CASE WHEN $3 = 'submit' THEN $4 ELSE submitted_at END,
                    reviewed_at = CASE WHEN $3 IN ('request_correction','accept_review') THEN $4 ELSE reviewed_at END,
                    review_reason = CASE WHEN $3 IN ('request_correction','accept_review') THEN $5 ELSE review_reason END,
                    updated_at = now()
              WHERE id = $1",
            &[&task_id, &status, &action, &now, &reason],
        )
        .await
        .map_err(|_| TaskError::Unavailable)?;
        tx.execute(
            "INSERT INTO field_task_events (task_id, actor_id, action, detail, occurred_at)
             VALUES ($1,$2,$3,$4,$5)",
            &[
                &task_id,
                &actor_id,
                &action,
                &serde_json::json!({"reason": reason}),
                &now,
            ],
        )
        .await
        .map_err(|_| TaskError::Unavailable)?;
        tx.commit().await.map_err(|_| TaskError::Unavailable)?;
        Ok(task)
    }

    pub async fn open_conflict(
        &self,
        task_id: i64,
        reporter_id: i64,
        local_revision: &str,
        server_revision: &str,
        payload: serde_json::Value,
    ) -> Result<Conflict, TaskError> {
        if local_revision.is_empty()
            || server_revision.is_empty()
            || local_revision.len() > 128
            || server_revision.len() > 128
        {
            return Err(TaskError::Invalid);
        }
        let c = self.db.get().await.map_err(|_| TaskError::Unavailable)?;
        let row = c
            .query_one(
                "INSERT INTO field_task_conflicts
                 (task_id, reporter_id, local_revision, server_revision, payload)
                 VALUES ($1,$2,$3,$4,$5)
                 ON CONFLICT (task_id, local_revision) DO UPDATE
                    SET server_revision = EXCLUDED.server_revision,
                        payload = EXCLUDED.payload
                 RETURNING id, task_id, local_revision, server_revision, payload, resolution",
                &[
                    &task_id,
                    &reporter_id,
                    &local_revision,
                    &server_revision,
                    &payload,
                ],
            )
            .await
            .map_err(|_| TaskError::Unavailable)?;
        Ok(Conflict {
            id: row.get(0),
            task_id: row.get(1),
            local_revision: row.get(2),
            server_revision: row.get(3),
            payload: row.get(4),
            resolution: row.get(5),
        })
    }

    pub async fn resolve_conflict(
        &self,
        conflict_id: i64,
        resolved_by: i64,
        resolution: &str,
        now: i64,
    ) -> Result<Conflict, TaskError> {
        if !matches!(resolution, "keep_local" | "keep_server" | "merged") {
            return Err(TaskError::Invalid);
        }
        let c = self.db.get().await.map_err(|_| TaskError::Unavailable)?;
        let row = c
            .query_opt(
                "UPDATE field_task_conflicts
                    SET resolution = $2, resolved_by = $3, resolved_at = $4
                  WHERE id = $1 AND resolution = 'pending'
                  RETURNING id, task_id, local_revision, server_revision, payload, resolution",
                &[&conflict_id, &resolution, &resolved_by, &now],
            )
            .await
            .map_err(|_| TaskError::Unavailable)?
            .ok_or(TaskError::NotFound)?;
        Ok(Conflict {
            id: row.get(0),
            task_id: row.get(1),
            local_revision: row.get(2),
            server_revision: row.get(3),
            payload: row.get(4),
            resolution: row.get(5),
        })
    }

    pub async fn record_evidence(&self, params: EvidenceParams) -> Result<Evidence, TaskError> {
        if !matches!(params.content_type.as_str(), "image/jpeg" | "image/png")
            || !(1..=5 * 1024 * 1024).contains(&params.byte_size)
            || params.sha256.len() != 64
            || !params
                .sha256
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return Err(TaskError::Invalid);
        }
        let c = self.db.get().await.map_err(|_| TaskError::Unavailable)?;
        let row = c
            .query_one(
                "INSERT INTO field_evidence
                 (task_id, observation_id, device_id, uploader_id, content_type, byte_size,
                  content_sha256, capture_time, latitude, longitude, accuracy_m)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
                 RETURNING id, task_id, observation_id, content_sha256, capture_time, accuracy_m",
                &[
                    &params.task_id,
                    &params.observation_id,
                    &params.device_id,
                    &params.uploader_id,
                    &params.content_type,
                    &params.byte_size,
                    &params.sha256,
                    &params.capture_time,
                    &params.latitude,
                    &params.longitude,
                    &params.accuracy_m,
                ],
            )
            .await
            .map_err(|_| TaskError::Unavailable)?;
        Ok(Evidence {
            id: row.get(0),
            task_id: row.get(1),
            observation_id: row.get(2),
            content_sha256: row.get(3),
            capture_time: row.get(4),
            accuracy_m: row.get(5),
        })
    }
}

fn task_status_text(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Assigned => "assigned",
        TaskStatus::Accepted => "accepted",
        TaskStatus::Draft => "draft",
        TaskStatus::Submitted => "submitted",
        TaskStatus::CorrectionRequired => "correction_required",
        TaskStatus::Completed => "completed",
        TaskStatus::Cancelled => "cancelled",
    }
}

fn task_status(value: &str) -> TaskStatus {
    match value {
        "accepted" => TaskStatus::Accepted,
        "draft" => TaskStatus::Draft,
        "submitted" => TaskStatus::Submitted,
        "correction_required" => TaskStatus::CorrectionRequired,
        "completed" => TaskStatus::Completed,
        "cancelled" => TaskStatus::Cancelled,
        _ => TaskStatus::Assigned,
    }
}

fn task_from_row(row: &tokio_postgres::Row) -> Task {
    Task {
        id: row.get(0),
        unit_id: row.get(1),
        assignee_id: row.get(2),
        supervisor_id: row.get(3),
        title: row.get(4),
        instructions: row.get(5),
        priority: row.get(6),
        status: task_status(row.get::<_, String>(7).as_str()),
        schema_version: row.get(8),
        evidence_required: row.get(9),
        due_at: row.get(10),
    }
}
