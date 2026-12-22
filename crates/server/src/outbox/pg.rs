//! PostgreSQL outbox on `outbox_events` (migration 0001). Claims use row locks with
//! SKIP LOCKED, so two workers never receive the same unexpired lease.

use async_trait::async_trait;
use tokio_postgres::Row;

use super::store::{OutboxError, OutboxEvent, OutboxStatus, OutboxStore};
use crate::db::Db;

pub struct PgOutbox {
    db: Db,
}

impl PgOutbox {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, OutboxError> {
        self.db.get().await.map_err(|_| OutboxError::Unavailable)
    }
}

const COLS: &str = "id, topic, payload::text AS payload, attempts,
    EXTRACT(EPOCH FROM available_at)::bigint AS available_at,
    lease_owner,
    EXTRACT(EPOCH FROM lease_expires)::bigint AS lease_expires,
    completed_at IS NOT NULL AS completed, dead_lettered_at IS NOT NULL AS dead,
    last_error";

fn from_row(r: &Row) -> Result<OutboxEvent, OutboxError> {
    let status = if r.get::<_, bool>("completed") {
        OutboxStatus::Completed
    } else if r.get::<_, bool>("dead") {
        OutboxStatus::DeadLetter
    } else if r.get::<_, Option<String>>("lease_owner").is_some() {
        OutboxStatus::Leased
    } else {
        OutboxStatus::Pending
    };
    Ok(OutboxEvent {
        id: r.get("id"),
        topic: r.get("topic"),
        payload: r.get("payload"),
        attempts: r.get::<_, i32>("attempts") as u32,
        available_at: r.get("available_at"),
        lease_owner: r.get("lease_owner"),
        lease_expires: r.get("lease_expires"),
        status,
        last_error: r.get("last_error"),
    })
}

#[async_trait]
impl OutboxStore for PgOutbox {
    async fn enqueue(
        &self,
        topic: &str,
        payload: &str,
        now: i64,
    ) -> Result<OutboxEvent, OutboxError> {
        let json: serde_json::Value =
            serde_json::from_str(payload).map_err(|_| OutboxError::InvalidPayload)?;
        let c = self.conn().await?;
        let row = c
            .query_one(
                "INSERT INTO outbox_events (topic, payload, available_at)
                 VALUES ($1, $2, to_timestamp($3::float8)) RETURNING id",
                &[&topic, &json, &(now as f64)],
            )
            .await
            .map_err(|_| OutboxError::Unavailable)?;
        self.get(row.get(0)).await
    }

    async fn claim(
        &self,
        owner: &str,
        now: i64,
        lease_secs: i64,
    ) -> Result<Option<OutboxEvent>, OutboxError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                &format!(
                    "UPDATE outbox_events e
                        SET lease_owner = $1,
                            lease_expires = to_timestamp($2::float8 + $3::float8),
                            attempts = e.attempts + 1
                      WHERE e.id = (
                            SELECT id FROM outbox_events
                             WHERE completed_at IS NULL AND dead_lettered_at IS NULL
                               AND available_at <= to_timestamp($2::float8)
                               AND (lease_owner IS NULL OR lease_expires <= to_timestamp($2::float8))
                             ORDER BY available_at, id
                             FOR UPDATE SKIP LOCKED
                             LIMIT 1)
                  RETURNING {COLS}"
                ),
                &[&owner, &(now as f64), &(lease_secs as f64)],
            )
            .await
            .map_err(|_| OutboxError::Unavailable)?;
        rows.first().map(from_row).transpose()
    }

    async fn heartbeat(
        &self,
        id: i64,
        owner: &str,
        now: i64,
        lease_secs: i64,
    ) -> Result<(), OutboxError> {
        let c = self.conn().await?;
        let n = c
            .execute(
                "UPDATE outbox_events
                    SET lease_expires = to_timestamp($3::float8 + $4::float8)
                  WHERE id = $1 AND lease_owner = $2 AND completed_at IS NULL
                    AND dead_lettered_at IS NULL AND lease_expires > to_timestamp($3::float8)",
                &[&id, &owner, &(now as f64), &(lease_secs as f64)],
            )
            .await
            .map_err(|_| OutboxError::Unavailable)?;
        if n == 1 {
            Ok(())
        } else {
            Err(OutboxError::LeaseNotHeld)
        }
    }

    async fn complete(&self, id: i64, owner: &str) -> Result<(), OutboxError> {
        let c = self.conn().await?;
        let n = c
            .execute(
                "UPDATE outbox_events
                    SET completed_at = now(), lease_owner = NULL, lease_expires = NULL
                  WHERE id = $1 AND lease_owner = $2 AND completed_at IS NULL",
                &[&id, &owner],
            )
            .await
            .map_err(|_| OutboxError::Unavailable)?;
        if n == 1 {
            return Ok(());
        }
        let ev = self.get(id).await?;
        if ev.status == OutboxStatus::Completed {
            Err(OutboxError::AlreadyCompleted)
        } else {
            Err(OutboxError::LeaseNotHeld)
        }
    }

    async fn retry(
        &self,
        id: i64,
        owner: &str,
        available_at: i64,
        error: &str,
    ) -> Result<(), OutboxError> {
        let c = self.conn().await?;
        let n = c
            .execute(
                "UPDATE outbox_events
                    SET available_at = to_timestamp($3::float8), lease_owner = NULL,
                        lease_expires = NULL, last_error = $4
                  WHERE id = $1 AND lease_owner = $2 AND completed_at IS NULL AND dead_lettered_at IS NULL",
                &[&id, &owner, &(available_at as f64), &error],
            )
            .await
            .map_err(|_| OutboxError::Unavailable)?;
        if n == 1 {
            Ok(())
        } else {
            Err(OutboxError::LeaseNotHeld)
        }
    }

    async fn dead_letter(&self, id: i64, owner: &str, error: &str) -> Result<(), OutboxError> {
        let c = self.conn().await?;
        let n = c
            .execute(
                "UPDATE outbox_events
                    SET dead_lettered_at = now(), lease_owner = NULL, lease_expires = NULL, last_error = $3
                  WHERE id = $1 AND lease_owner = $2 AND completed_at IS NULL AND dead_lettered_at IS NULL",
                &[&id, &owner, &error],
            )
            .await
            .map_err(|_| OutboxError::Unavailable)?;
        if n == 1 {
            Ok(())
        } else {
            Err(OutboxError::LeaseNotHeld)
        }
    }

    async fn get(&self, id: i64) -> Result<OutboxEvent, OutboxError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!("SELECT {COLS} FROM outbox_events WHERE id = $1"),
                &[&id],
            )
            .await
            .map_err(|_| OutboxError::Unavailable)?
            .ok_or(OutboxError::NotFound)?;
        from_row(&row)
    }
}
