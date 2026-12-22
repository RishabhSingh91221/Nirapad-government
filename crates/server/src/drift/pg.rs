//! PostgreSQL drift store (migration 0016). Approval locks the proposal row, so two approvers
//! cannot both approve it, and supersedes the previous baseline in the same transaction.

use std::collections::BTreeMap;

use async_trait::async_trait;
use tokio_postgres::{error::SqlState, Row};

use super::service::{Baseline, DriftError, DriftFinding, DriftReport, DriftStore, NewCheck};
use crate::db::Db;

pub struct PgDriftStore {
    db: Db,
}

impl PgDriftStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, DriftError> {
        self.db.get().await.map_err(|_| DriftError::Unavailable)
    }
}

const BCOLS: &str = "id, environment, status, proposed_by, approved_by, entries";

fn baseline_from_row(r: &Row) -> Result<Baseline, DriftError> {
    let entries: serde_json::Value = r.get("entries");
    Ok(Baseline {
        id: r.get("id"),
        environment: r.get("environment"),
        status: r.get("status"),
        proposed_by: r.get("proposed_by"),
        approved_by: r.get("approved_by"),
        entries: serde_json::from_value::<BTreeMap<String, String>>(entries)
            .map_err(|_| DriftError::Unavailable)?,
    })
}

/// Foreign-key failures mean a referenced account is missing; check failures mean the approver
/// is the proposer (the table enforces it as a second line of defence).
fn map_write_error(e: tokio_postgres::Error) -> DriftError {
    match e.code() {
        Some(c) if *c == SqlState::FOREIGN_KEY_VIOLATION => DriftError::NotFound,
        Some(c) if *c == SqlState::CHECK_VIOLATION => DriftError::SameApprover,
        _ => DriftError::Unavailable,
    }
}

#[async_trait]
impl DriftStore for PgDriftStore {
    async fn propose(
        &self,
        environment: &str,
        entries: &BTreeMap<String, String>,
        proposed_by: i64,
        at: i64,
    ) -> Result<Baseline, DriftError> {
        let value = serde_json::to_value(entries).map_err(|_| DriftError::Unavailable)?;
        let c = self.conn().await?;
        let row = c
            .query_one(
                &format!(
                    "INSERT INTO config_baselines (environment, entries, status, proposed_by, proposed_at)
                     VALUES ($1, $2, 'proposed', $3, $4) RETURNING {BCOLS}"
                ),
                &[&environment, &value, &proposed_by, &at],
            )
            .await
            .map_err(map_write_error)?;
        baseline_from_row(&row)
    }

    async fn get(&self, id: i64) -> Result<Baseline, DriftError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!("SELECT {BCOLS} FROM config_baselines WHERE id = $1"),
                &[&id],
            )
            .await
            .map_err(|_| DriftError::Unavailable)?
            .ok_or(DriftError::NotFound)?;
        baseline_from_row(&row)
    }

    async fn approve(&self, id: i64, approved_by: i64, at: i64) -> Result<Baseline, DriftError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(|_| DriftError::Unavailable)?;
        let row = tx
            .query_opt(
                "SELECT environment, status FROM config_baselines WHERE id = $1 FOR UPDATE",
                &[&id],
            )
            .await
            .map_err(|_| DriftError::Unavailable)?
            .ok_or(DriftError::NotFound)?;
        let environment: String = row.get(0);
        let status: String = row.get(1);
        if status != "proposed" {
            return Err(DriftError::NotPending);
        }
        tx.execute(
            "UPDATE config_baselines SET status = 'superseded'
             WHERE environment = $1 AND status = 'approved'",
            &[&environment],
        )
        .await
        .map_err(|_| DriftError::Unavailable)?;
        let updated = tx
            .query_one(
                &format!(
                    "UPDATE config_baselines SET status = 'approved', approved_by = $2, approved_at = $3
                     WHERE id = $1 RETURNING {BCOLS}"
                ),
                &[&id, &approved_by, &at],
            )
            .await
            .map_err(map_write_error)?;
        let baseline = baseline_from_row(&updated)?;
        tx.commit().await.map_err(|_| DriftError::Unavailable)?;
        Ok(baseline)
    }

    async fn approved(&self, environment: &str) -> Result<Option<Baseline>, DriftError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!("SELECT {BCOLS} FROM config_baselines WHERE environment = $1 AND status = 'approved'"),
                &[&environment],
            )
            .await
            .map_err(|_| DriftError::Unavailable)?;
        row.as_ref().map(baseline_from_row).transpose()
    }

    async fn record_check(&self, check: NewCheck<'_>) -> Result<i64, DriftError> {
        let findings = serde_json::to_value(check.findings).map_err(|_| DriftError::Unavailable)?;
        let c = self.conn().await?;
        let row = c
            .query_one(
                "INSERT INTO drift_checks (environment, baseline_id, ok, findings, incident_id, checked_by, checked_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
                &[
                    &check.environment,
                    &check.baseline_id,
                    &check.ok,
                    &findings,
                    &check.incident_id,
                    &check.checked_by,
                    &check.at,
                ],
            )
            .await
            .map_err(map_write_error)?;
        Ok(row.get(0))
    }

    async fn checks(&self, environment: &str, limit: i64) -> Result<Vec<DriftReport>, DriftError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT id, environment, baseline_id, ok, findings, incident_id FROM drift_checks
                 WHERE environment = $1 ORDER BY id DESC LIMIT $2",
                &[&environment, &limit],
            )
            .await
            .map_err(|_| DriftError::Unavailable)?;
        rows.iter()
            .map(|r| {
                let findings: serde_json::Value = r.get("findings");
                Ok(DriftReport {
                    check_id: r.get("id"),
                    environment: r.get("environment"),
                    baseline_id: r.get("baseline_id"),
                    ok: r.get("ok"),
                    findings: serde_json::from_value::<Vec<DriftFinding>>(findings)
                        .map_err(|_| DriftError::Unavailable)?,
                    incident_id: r.get("incident_id"),
                })
            })
            .collect()
    }
}
