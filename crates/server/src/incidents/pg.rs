//! PostgreSQL incident store (migration 0016). Transitions run in one transaction and succeed
//! only from the expected status, so two concurrent actions cannot both move an incident.

use async_trait::async_trait;
use tokio_postgres::{error::SqlState, Row};

use super::service::{Incident, IncidentError, IncidentEvent, IncidentStore, Severity, Status};
use crate::db::Db;

pub struct PgIncidentStore {
    db: Db,
}

impl PgIncidentStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, IncidentError> {
        self.db.get().await.map_err(|_| IncidentError::Unavailable)
    }
}

const COLS: &str = "id, title, severity, status, owner_id, opened_by, containment, \
                    closure_evidence, closed_by, opened_at, closed_at";

fn incident_from_row(r: &Row) -> Result<Incident, IncidentError> {
    let severity: String = r.get("severity");
    let status: String = r.get("status");
    Ok(Incident {
        id: r.get("id"),
        title: r.get("title"),
        severity: Severity::parse(&severity).ok_or(IncidentError::Unavailable)?,
        status: Status::parse(&status).ok_or(IncidentError::Unavailable)?,
        owner_id: r.get("owner_id"),
        opened_by: r.get("opened_by"),
        containment: r.get("containment"),
        closure_evidence: r.get("closure_evidence"),
        closed_by: r.get("closed_by"),
        opened_at: r.get("opened_at"),
        closed_at: r.get("closed_at"),
    })
}

fn event_from_row(r: &Row) -> IncidentEvent {
    IncidentEvent {
        incident_id: r.get("incident_id"),
        actor_id: r.get("actor_id"),
        kind: r.get("kind"),
        note: r.get("note"),
        at: r.get("at"),
    }
}

/// A foreign-key failure means a referenced account does not exist.
fn map_write_error(e: tokio_postgres::Error) -> IncidentError {
    match e.code() {
        Some(c) if *c == SqlState::FOREIGN_KEY_VIOLATION => IncidentError::NotFound,
        _ => IncidentError::Unavailable,
    }
}

#[async_trait]
impl IncidentStore for PgIncidentStore {
    async fn insert(
        &self,
        title: &str,
        severity: Severity,
        owner_id: i64,
        opened_by: i64,
        at: i64,
    ) -> Result<Incident, IncidentError> {
        let mut c = self.conn().await?;
        let tx = c
            .transaction()
            .await
            .map_err(|_| IncidentError::Unavailable)?;
        let row = tx
            .query_one(
                &format!(
                    "INSERT INTO incidents (title, severity, owner_id, opened_by, opened_at)
                     VALUES ($1, $2, $3, $4, $5) RETURNING {COLS}"
                ),
                &[&title, &severity.as_str(), &owner_id, &opened_by, &at],
            )
            .await
            .map_err(map_write_error)?;
        let incident = incident_from_row(&row)?;
        tx.execute(
            "INSERT INTO incident_events (incident_id, actor_id, kind, note, at)
             VALUES ($1, $2, 'opened', $3, $4)",
            &[&incident.id, &opened_by, &title, &at],
        )
        .await
        .map_err(|_| IncidentError::Unavailable)?;
        tx.commit().await.map_err(|_| IncidentError::Unavailable)?;
        Ok(incident)
    }

    async fn get(&self, id: i64) -> Result<Incident, IncidentError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!("SELECT {COLS} FROM incidents WHERE id = $1"),
                &[&id],
            )
            .await
            .map_err(|_| IncidentError::Unavailable)?;
        match row {
            Some(r) => incident_from_row(&r),
            None => Err(IncidentError::NotFound),
        }
    }

    async fn list(&self, limit: i64) -> Result<Vec<Incident>, IncidentError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                &format!("SELECT {COLS} FROM incidents ORDER BY id DESC LIMIT $1"),
                &[&limit],
            )
            .await
            .map_err(|_| IncidentError::Unavailable)?;
        rows.iter().map(incident_from_row).collect()
    }

    async fn transition(
        &self,
        id: i64,
        from: Status,
        to: Status,
        actor_id: i64,
        text: &str,
        at: i64,
    ) -> Result<Incident, IncidentError> {
        let mut c = self.conn().await?;
        let tx = c
            .transaction()
            .await
            .map_err(|_| IncidentError::Unavailable)?;
        let updated = match to {
            Status::Contained => {
                tx.query_opt(
                    &format!(
                        "UPDATE incidents SET status = 'contained', containment = $2
                         WHERE id = $1 AND status = $3 RETURNING {COLS}"
                    ),
                    &[&id, &text, &from.as_str()],
                )
                .await
            }
            Status::Closed => {
                tx.query_opt(
                    &format!(
                        "UPDATE incidents SET status = 'closed', closure_evidence = $2,
                         closed_by = $4, closed_at = $5
                         WHERE id = $1 AND status = $3 RETURNING {COLS}"
                    ),
                    &[&id, &text, &from.as_str(), &actor_id, &at],
                )
                .await
            }
            Status::Open => return Err(IncidentError::InvalidTransition(Status::Open.as_str())),
        }
        .map_err(map_write_error)?;

        let row = match updated {
            Some(row) => row,
            None => {
                // Distinguish a missing incident from one that is no longer in the expected state.
                let current = tx
                    .query_opt("SELECT status FROM incidents WHERE id = $1", &[&id])
                    .await
                    .map_err(|_| IncidentError::Unavailable)?;
                return Err(match current {
                    None => IncidentError::NotFound,
                    Some(r) => {
                        let s: String = r.get(0);
                        IncidentError::InvalidTransition(
                            Status::parse(&s).map(|v| v.as_str()).unwrap_or("unknown"),
                        )
                    }
                });
            }
        };
        let incident = incident_from_row(&row)?;
        tx.execute(
            "INSERT INTO incident_events (incident_id, actor_id, kind, note, at)
             VALUES ($1, $2, $3, $4, $5)",
            &[&id, &actor_id, &to.as_str(), &text, &at],
        )
        .await
        .map_err(|_| IncidentError::Unavailable)?;
        tx.commit().await.map_err(|_| IncidentError::Unavailable)?;
        Ok(incident)
    }

    async fn note(
        &self,
        id: i64,
        actor_id: i64,
        text: &str,
        at: i64,
    ) -> Result<IncidentEvent, IncidentError> {
        let c = self.conn().await?;
        let exists = c
            .query_opt("SELECT 1 FROM incidents WHERE id = $1", &[&id])
            .await
            .map_err(|_| IncidentError::Unavailable)?;
        if exists.is_none() {
            return Err(IncidentError::NotFound);
        }
        let row = c
            .query_one(
                "INSERT INTO incident_events (incident_id, actor_id, kind, note, at)
                 VALUES ($1, $2, 'note', $3, $4)
                 RETURNING incident_id, actor_id, kind, note, at",
                &[&id, &actor_id, &text, &at],
            )
            .await
            .map_err(|_| IncidentError::Unavailable)?;
        Ok(event_from_row(&row))
    }

    async fn events(&self, id: i64) -> Result<Vec<IncidentEvent>, IncidentError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT incident_id, actor_id, kind, note, at FROM incident_events
                 WHERE incident_id = $1 ORDER BY id",
                &[&id],
            )
            .await
            .map_err(|_| IncidentError::Unavailable)?;
        Ok(rows.iter().map(event_from_row).collect())
    }
}
