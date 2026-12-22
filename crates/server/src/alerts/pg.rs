//! PostgreSQL shadow-alert store (tables `alert_drafts`, `alert_approvals`; migration 0001).

use async_trait::async_trait;
use nirapad_domain::alert::{state_label, AlertState, ShadowAlert};
use nirapad_domain::hazard::HazardState;
use tokio_postgres::error::SqlState;

use super::service::{approval_step, AlertServiceError, AlertStore};
use crate::db::Db;

pub struct PgAlertStore {
    db: Db,
}

impl PgAlertStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, AlertServiceError> {
        self.db
            .get()
            .await
            .map_err(|_| AlertServiceError::Unavailable)
    }
}

fn level_str(l: HazardState) -> &'static str {
    match l {
        HazardState::Normal => "NORMAL",
        HazardState::Watch => "WATCH",
        HazardState::Warning => "WARNING",
        HazardState::Emergency => "EMERGENCY",
    }
}

fn parse_level(s: &str) -> Result<HazardState, AlertServiceError> {
    match s {
        "NORMAL" => Ok(HazardState::Normal),
        "WATCH" => Ok(HazardState::Watch),
        "WARNING" => Ok(HazardState::Warning),
        "EMERGENCY" => Ok(HazardState::Emergency),
        _ => Err(AlertServiceError::Unavailable),
    }
}

fn parse_state(s: &str) -> Result<AlertState, AlertServiceError> {
    match s {
        "draft" => Ok(AlertState::Draft),
        "pending_approval" => Ok(AlertState::PendingApproval),
        "approved_shadow" => Ok(AlertState::ApprovedShadow),
        "rejected" => Ok(AlertState::Rejected),
        "superseded" => Ok(AlertState::Superseded),
        "expired" => Ok(AlertState::Expired),
        _ => Err(AlertServiceError::Unavailable),
    }
}

#[async_trait]
impl AlertStore for PgAlertStore {
    async fn create_draft(&self, alert: ShadowAlert) -> Result<ShadowAlert, AlertServiceError> {
        let c = self.conn().await?;
        let row = c
            .query_one(
                "INSERT INTO alert_drafts (unit_id, level, state, requester_id)
                 VALUES ($1, $2, $3, $4) RETURNING id",
                &[
                    &alert.unit_id,
                    &level_str(alert.level),
                    &state_label(AlertState::PendingApproval),
                    &alert.requester_id,
                ],
            )
            .await
            .map_err(|e| match e.code() {
                // The unit or requester does not exist.
                Some(c) if *c == SqlState::FOREIGN_KEY_VIOLATION => AlertServiceError::NotFound,
                _ => AlertServiceError::Unavailable,
            })?;
        Ok(ShadowAlert {
            id: row.get(0),
            state: AlertState::PendingApproval,
            ..alert
        })
    }

    async fn get(&self, id: i64) -> Result<ShadowAlert, AlertServiceError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT unit_id, level, state, requester_id FROM alert_drafts WHERE id = $1",
                &[&id],
            )
            .await
            .map_err(|_| AlertServiceError::Unavailable)?
            .ok_or(AlertServiceError::NotFound)?;
        Ok(ShadowAlert {
            id,
            unit_id: row.get(0),
            level: parse_level(row.get::<_, &str>(1))?,
            state: parse_state(row.get::<_, &str>(2))?,
            requester_id: row.get(3),
        })
    }

    async fn set_state(&self, id: i64, state: AlertState) -> Result<(), AlertServiceError> {
        if matches!(state, AlertState::ApprovedShadow | AlertState::Rejected) {
            return Err(AlertServiceError::Approval(
                "approval and rejection must be recorded through their review methods".into(),
            ));
        }
        let c = self.conn().await?;
        let n = c
            .execute(
                "UPDATE alert_drafts SET state = $2, updated_at = now() WHERE id = $1",
                &[&id, &state_label(state)],
            )
            .await
            .map_err(|_| AlertServiceError::Unavailable)?;
        if n == 1 {
            Ok(())
        } else {
            Err(AlertServiceError::NotFound)
        }
    }

    async fn add_approver(&self, id: i64, approver_id: i64) -> Result<Vec<i64>, AlertServiceError> {
        self.get(id).await?;
        let c = self.conn().await?;
        c.execute(
            "INSERT INTO alert_approvals (alert_id, approver_id, decision)
             VALUES ($1, $2, 'approve') ON CONFLICT (alert_id, approver_id) DO NOTHING",
            &[&id, &approver_id],
        )
        .await
        .map_err(|_| AlertServiceError::Unavailable)?;
        self.approvers(id).await
    }

    async fn approvers(&self, id: i64) -> Result<Vec<i64>, AlertServiceError> {
        self.get(id).await?;
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT approver_id FROM alert_approvals
                  WHERE alert_id = $1 AND decision = 'approve' ORDER BY id",
                &[&id],
            )
            .await
            .map_err(|_| AlertServiceError::Unavailable)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    async fn record_approval(
        &self,
        id: i64,
        approver_id: i64,
    ) -> Result<ShadowAlert, AlertServiceError> {
        let mut c = self.conn().await?;
        let tx = c
            .transaction()
            .await
            .map_err(|_| AlertServiceError::Unavailable)?;
        // Row lock: a concurrent approver blocks here until this transaction ends, then reads
        // the approvals committed before it. Dropping `tx` on error rolls everything back.
        let row = tx
            .query_opt(
                "SELECT unit_id, level, state, requester_id FROM alert_drafts WHERE id = $1 FOR UPDATE",
                &[&id],
            )
            .await
            .map_err(|_| AlertServiceError::Unavailable)?
            .ok_or(AlertServiceError::NotFound)?;
        let alert = ShadowAlert {
            id,
            unit_id: row.get(0),
            level: parse_level(row.get::<_, &str>(1))?,
            state: parse_state(row.get::<_, &str>(2))?,
            requester_id: row.get(3),
        };
        let prior_decision = tx
            .query_opt(
                "SELECT decision FROM alert_approvals
                  WHERE alert_id = $1 AND approver_id = $2",
                &[&id, &approver_id],
            )
            .await
            .map_err(|_| AlertServiceError::Unavailable)?;
        if prior_decision.is_some() {
            return Err(AlertServiceError::Approval(
                "reviewer already recorded a decision".into(),
            ));
        }
        let existing: Vec<i64> = tx
            .query(
                "SELECT approver_id FROM alert_approvals
                  WHERE alert_id = $1 AND decision = 'approve' ORDER BY id",
                &[&id],
            )
            .await
            .map_err(|_| AlertServiceError::Unavailable)?
            .iter()
            .map(|r| r.get(0))
            .collect();
        let next = approval_step(&alert, &existing, approver_id)?;
        tx.execute(
            "INSERT INTO alert_approvals (alert_id, approver_id, decision)
             VALUES ($1, $2, 'approve') ON CONFLICT (alert_id, approver_id) DO NOTHING",
            &[&id, &approver_id],
        )
        .await
        .map_err(|_| AlertServiceError::Unavailable)?;
        if next == AlertState::ApprovedShadow {
            tx.execute(
                "UPDATE alert_drafts SET state = $2, updated_at = now() WHERE id = $1",
                &[&id, &state_label(next)],
            )
            .await
            .map_err(|_| AlertServiceError::Unavailable)?;
        }
        tx.commit()
            .await
            .map_err(|_| AlertServiceError::Unavailable)?;
        Ok(ShadowAlert {
            state: next,
            ..alert
        })
    }

    async fn record_rejection(
        &self,
        id: i64,
        reviewer_id: i64,
        reason: &str,
    ) -> Result<ShadowAlert, AlertServiceError> {
        if reason.trim().is_empty() {
            return Err(AlertServiceError::RejectReasonRequired);
        }

        let mut c = self.conn().await?;
        let tx = c
            .transaction()
            .await
            .map_err(|_| AlertServiceError::Unavailable)?;
        let row = tx
            .query_opt(
                "SELECT unit_id, level, state, requester_id
                   FROM alert_drafts WHERE id = $1 FOR UPDATE",
                &[&id],
            )
            .await
            .map_err(|_| AlertServiceError::Unavailable)?
            .ok_or(AlertServiceError::NotFound)?;
        let alert = ShadowAlert {
            id,
            unit_id: row.get(0),
            level: parse_level(row.get::<_, &str>(1))?,
            state: parse_state(row.get::<_, &str>(2))?,
            requester_id: row.get(3),
        };
        if alert.state != AlertState::PendingApproval {
            return Err(AlertServiceError::NotPending);
        }
        if reviewer_id <= 0 || reviewer_id == alert.requester_id {
            return Err(AlertServiceError::Approval(
                "requester cannot reject own alert".into(),
            ));
        }
        let existing = tx
            .query_opt(
                "SELECT decision FROM alert_approvals
                  WHERE alert_id = $1 AND approver_id = $2",
                &[&id, &reviewer_id],
            )
            .await
            .map_err(|_| AlertServiceError::Unavailable)?;
        if existing.is_some() {
            return Err(AlertServiceError::Approval(
                "reviewer already recorded a decision".into(),
            ));
        }
        tx.execute(
            "INSERT INTO alert_approvals (alert_id, approver_id, decision, reason)
             VALUES ($1, $2, 'reject', $3)",
            &[&id, &reviewer_id, &reason],
        )
        .await
        .map_err(|e| match e.code() {
            Some(code) if *code == SqlState::UNIQUE_VIOLATION => AlertServiceError::Approval(
                "reviewer already recorded a decision".into(),
            ),
            _ => AlertServiceError::Unavailable,
        })?;
        tx.execute(
            "UPDATE alert_drafts SET state = $2, updated_at = now() WHERE id = $1",
            &[&id, &state_label(AlertState::Rejected)],
        )
        .await
        .map_err(|_| AlertServiceError::Unavailable)?;
        tx.commit()
            .await
            .map_err(|_| AlertServiceError::Unavailable)?;
        Ok(ShadowAlert {
            state: AlertState::Rejected,
            ..alert
        })
    }
}
