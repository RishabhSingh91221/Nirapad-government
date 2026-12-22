//! PostgreSQL hazard store: `hazard_thresholds` (approval) and `hazard_transitions` (history).

use async_trait::async_trait;
use nirapad_domain::hazard::{HazardState, ThresholdSet};
use serde_json::json;
use tokio_postgres::error::SqlState;

use super::service::{
    next_state, HazardServiceError, HazardStore, ThresholdStatus, ThresholdVersion, UnitHazardState,
};
use crate::db::Db;

pub struct PgHazardStore {
    db: Db,
}

impl PgHazardStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, HazardServiceError> {
        self.db
            .get()
            .await
            .map_err(|_| HazardServiceError::Unavailable)
    }
}

pub(crate) fn level_str(l: HazardState) -> &'static str {
    match l {
        HazardState::Normal => "NORMAL",
        HazardState::Watch => "WATCH",
        HazardState::Warning => "WARNING",
        HazardState::Emergency => "EMERGENCY",
    }
}

pub(crate) fn parse_level(s: &str) -> Result<HazardState, HazardServiceError> {
    match s {
        "NORMAL" => Ok(HazardState::Normal),
        "WATCH" => Ok(HazardState::Watch),
        "WARNING" => Ok(HazardState::Warning),
        "EMERGENCY" => Ok(HazardState::Emergency),
        _ => Err(HazardServiceError::Unavailable),
    }
}

fn parse_status(s: &str) -> Result<ThresholdStatus, HazardServiceError> {
    match s {
        "proposed" => Ok(ThresholdStatus::Proposed),
        "approved" => Ok(ThresholdStatus::Approved),
        "superseded" => Ok(ThresholdStatus::Superseded),
        _ => Err(HazardServiceError::Unavailable),
    }
}

fn threshold_from_row(row: &tokio_postgres::Row) -> Result<ThresholdVersion, HazardServiceError> {
    let id: i64 = row.get("id");
    Ok(ThresholdVersion {
        id,
        thresholds: ThresholdSet {
            version: row.get("version"),
            watch: row.get("watch"),
            warning: row.get("warning"),
            emergency: row.get("emergency"),
            hysteresis: row.get("hysteresis"),
        },
        status: parse_status(row.get::<_, &str>("status"))?,
        proposed_by: row.get("proposed_by"),
        approved_by: row.get("approved_by"),
    })
}

const THRESHOLD_COLS: &str =
    "id, version, watch, warning, emergency, hysteresis, status, proposed_by, approved_by";

#[async_trait]
impl HazardStore for PgHazardStore {
    async fn propose_thresholds(
        &self,
        thresholds: ThresholdSet,
        proposed_by: i64,
    ) -> Result<ThresholdVersion, HazardServiceError> {
        thresholds
            .validate()
            .map_err(|_| HazardServiceError::InvalidThresholds)?;
        let c = self.conn().await?;
        // Version equals the row id, as in the in-memory store.
        let row = c
            .query_one(
                "WITH n AS (SELECT nextval(pg_get_serial_sequence('hazard_thresholds', 'id')) AS id)
                 INSERT INTO hazard_thresholds
                    (id, version, watch, warning, emergency, hysteresis, status, proposed_by)
                 SELECT n.id, n.id, $1, $2, $3, $4, 'proposed', $5 FROM n
                 RETURNING id",
                &[
                    &thresholds.watch,
                    &thresholds.warning,
                    &thresholds.emergency,
                    &thresholds.hysteresis,
                    &proposed_by,
                ],
            )
            .await
            .map_err(|e| match e.code() {
                Some(c) if *c == SqlState::FOREIGN_KEY_VIOLATION => HazardServiceError::NotFound,
                _ => HazardServiceError::Unavailable,
            })?;
        self.get_thresholds(row.get(0)).await
    }

    async fn approve_thresholds(
        &self,
        id: i64,
        approver_id: i64,
    ) -> Result<ThresholdVersion, HazardServiceError> {
        let mut c = self.conn().await?;
        let tx = c
            .transaction()
            .await
            .map_err(|_| HazardServiceError::Unavailable)?;
        let row = tx
            .query_opt(
                &format!("SELECT {THRESHOLD_COLS} FROM hazard_thresholds WHERE id = $1 FOR UPDATE"),
                &[&id],
            )
            .await
            .map_err(|_| HazardServiceError::Unavailable)?
            .ok_or(HazardServiceError::NotFound)?;
        let entry = threshold_from_row(&row)?;
        if entry.status != ThresholdStatus::Proposed {
            return Err(HazardServiceError::NotProposed);
        }
        if entry.proposed_by == approver_id {
            return Err(HazardServiceError::ProposerExcluded);
        }
        tx.execute(
            "UPDATE hazard_thresholds SET status = 'superseded' WHERE status = 'approved'",
            &[],
        )
        .await
        .map_err(|_| HazardServiceError::Unavailable)?;
        tx.execute(
            "UPDATE hazard_thresholds SET status = 'approved', approved_by = $2, approved_at = now()
              WHERE id = $1",
            &[&id, &approver_id],
        )
        .await
        .map_err(|_| HazardServiceError::Unavailable)?;
        tx.commit()
            .await
            .map_err(|_| HazardServiceError::Unavailable)?;
        self.get_thresholds(id).await
    }

    async fn get_thresholds(&self, id: i64) -> Result<ThresholdVersion, HazardServiceError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!("SELECT {THRESHOLD_COLS} FROM hazard_thresholds WHERE id = $1"),
                &[&id],
            )
            .await
            .map_err(|_| HazardServiceError::Unavailable)?
            .ok_or(HazardServiceError::NotFound)?;
        threshold_from_row(&row)
    }

    async fn latest_approved(&self) -> Result<Option<ThresholdVersion>, HazardServiceError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!(
                    "SELECT {THRESHOLD_COLS} FROM hazard_thresholds
                      WHERE status = 'approved' AND unit_id IS NULL ORDER BY id DESC LIMIT 1"
                ),
                &[],
            )
            .await
            .map_err(|_| HazardServiceError::Unavailable)?;
        row.as_ref().map(threshold_from_row).transpose()
    }

    async fn get_unit_state(
        &self,
        unit_id: i64,
    ) -> Result<Option<UnitHazardState>, HazardServiceError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT to_state, level_m, EXTRACT(EPOCH FROM evaluated_at)::bigint
                   FROM hazard_transitions WHERE unit_id = $1 ORDER BY id DESC LIMIT 1",
                &[&unit_id],
            )
            .await
            .map_err(|_| HazardServiceError::Unavailable)?;
        match row {
            None => Ok(None),
            Some(r) => Ok(Some(UnitHazardState {
                unit_id,
                state: parse_level(r.get::<_, &str>(0))?,
                last_level: r.get(1),
                updated_at: r.get(2),
            })),
        }
    }

    async fn evaluate_and_record(
        &self,
        unit_id: i64,
        level_m: f64,
        now: i64,
    ) -> Result<(HazardState, HazardState), HazardServiceError> {
        let mut c = self.conn().await?;
        let tx = c
            .transaction()
            .await
            .map_err(|_| HazardServiceError::Unavailable)?;
        // Serialise evaluations for this unit: the read of the current state and the append of
        // the next one happen under the unit's row lock.
        tx.query_opt(
            "SELECT id FROM geo_units WHERE id = $1 FOR UPDATE",
            &[&unit_id],
        )
        .await
        .map_err(|_| HazardServiceError::Unavailable)?
        .ok_or(HazardServiceError::NotFound)?;
        let approved = tx
            .query_opt(
                &format!(
                    "SELECT {THRESHOLD_COLS} FROM hazard_thresholds
                      WHERE status = 'approved' AND unit_id IS NULL ORDER BY id DESC LIMIT 1"
                ),
                &[],
            )
            .await
            .map_err(|_| HazardServiceError::Unavailable)?
            .ok_or(HazardServiceError::NoApproved)
            .and_then(|r| threshold_from_row(&r))?;
        let current = match tx
            .query_opt(
                "SELECT to_state FROM hazard_transitions WHERE unit_id = $1 ORDER BY id DESC LIMIT 1",
                &[&unit_id],
            )
            .await
            .map_err(|_| HazardServiceError::Unavailable)?
        {
            Some(r) => parse_level(r.get::<_, &str>(0))?,
            None => HazardState::Normal,
        };
        let next = next_state(current, level_m, &approved.thresholds)?;
        // Evidence keeps every input so the decision can be recomputed later (replay).
        let evidence = json!({
            "threshold_version": approved.id,
            "thresholds": approved.thresholds,
            "level_m": level_m,
        });
        tx.execute(
            "INSERT INTO hazard_transitions
                (unit_id, from_state, to_state, level_m, evidence, evaluated_at)
             VALUES ($1, $2, $3, $4, $5, to_timestamp($6::float8))",
            &[
                &unit_id,
                &level_str(current),
                &level_str(next),
                &level_m,
                &evidence,
                &(now as f64),
            ],
        )
        .await
        .map_err(|_| HazardServiceError::Unavailable)?;
        tx.commit()
            .await
            .map_err(|_| HazardServiceError::Unavailable)?;
        Ok((current, next))
    }
}
