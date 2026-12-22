//! PostgreSQL job store on `scheduled_jobs` (migration 0015) and `outbox_events`. The slot row
//! and the outbox event are written in one transaction; the UNIQUE (job_name, slot_at)
//! constraint makes a repeated slot a no-op.

use async_trait::async_trait;

use super::{JobError, JobStore, TOPIC};
use crate::db::Db;

pub struct PgJobStore {
    db: Db,
}

impl PgJobStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl JobStore for PgJobStore {
    async fn schedule(&self, name: &str, slot: i64, payload: &str) -> Result<bool, JobError> {
        let json: serde_json::Value =
            serde_json::from_str(payload).map_err(|_| JobError::Unavailable)?;
        let mut conn = self.db.get().await.map_err(|_| JobError::Unavailable)?;
        let tx = conn
            .transaction()
            .await
            .map_err(|_| JobError::Unavailable)?;

        let inserted = tx
            .query_opt(
                "INSERT INTO scheduled_jobs (job_name, slot_at)
                 VALUES ($1, to_timestamp($2::float8))
                 ON CONFLICT (job_name, slot_at) DO NOTHING
                 RETURNING id",
                &[&name, &(slot as f64)],
            )
            .await
            .map_err(|_| JobError::Unavailable)?;

        let Some(row) = inserted else {
            // Already recorded. Dropping the transaction rolls back an empty change.
            return Ok(false);
        };
        let job_row_id: i64 = row.get(0);

        let event = tx
            .query_one(
                "INSERT INTO outbox_events (topic, payload, available_at)
                 VALUES ($1, $2, now())
                 RETURNING id",
                &[&TOPIC, &json],
            )
            .await
            .map_err(|_| JobError::Unavailable)?;
        let event_id: i64 = event.get(0);

        tx.execute(
            "UPDATE scheduled_jobs SET outbox_event_id = $1 WHERE id = $2",
            &[&event_id, &job_row_id],
        )
        .await
        .map_err(|_| JobError::Unavailable)?;

        tx.commit().await.map_err(|_| JobError::Unavailable)?;
        Ok(true)
    }
}
