//! PostgreSQL store for acquisition sources. A report locks the source row, applies the domain
//! rule, and writes the derived state and the outcome in one transaction. Outcomes are append-only.

use nirapad_domain::source::{self, Health, Outcome, SourceError, SourceState};
use thiserror::Error;
use tokio_postgres::Row;

use crate::db::Db;

pub const KINDS: &[&str] = &["file_drop", "api_pull", "sensor_feed", "manual"];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SourceStoreError {
    #[error("source rule: {0}")]
    Rule(SourceError),
    #[error("source kind is not recognised")]
    BadKind,
    #[error("license review is invalid")]
    BadLicense,
    #[error("source is not registered")]
    NotFound,
    #[error("source code is already registered")]
    Duplicate,
    #[error("license review is not independent")]
    Conflict,
    #[error("store unavailable")]
    Unavailable,
}

fn unavailable<E>(_: E) -> SourceStoreError {
    SourceStoreError::Unavailable
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRecord {
    pub id: i64,
    pub code: String,
    pub kind: String,
    pub registered_at: i64,
    pub state: SourceState,
    pub health: Health,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LicenseReviewRecord {
    pub id: i64,
    pub source_id: i64,
    pub dataset_code: String,
    pub license_ref: String,
    pub evidence_ref: String,
    pub status: String,
    pub reviewed_by: i64,
    pub reviewed_at: i64,
}

fn from_row(r: &Row, now: i64) -> Result<SourceRecord, SourceStoreError> {
    let state = SourceState {
        stale_after_secs: r.get(4),
        consecutive_failures: u32::try_from(r.get::<_, i32>(5)).unwrap_or(0),
        last_success_at: r.get(6),
        last_report_at: r.get(7),
    };
    let health = source::health(&state, now);
    Ok(SourceRecord {
        id: r.get(0),
        code: r.get(1),
        kind: r.get(2),
        registered_at: r.get(3),
        state,
        health,
    })
}

pub struct PgSourceStore {
    db: Db,
}

impl PgSourceStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, SourceStoreError> {
        self.db.get().await.map_err(unavailable)
    }

    pub async fn register(
        &self,
        code: &str,
        kind: &str,
        stale_after_secs: i64,
        by: i64,
        now: i64,
    ) -> Result<SourceRecord, SourceStoreError> {
        source::validate_code(code).map_err(SourceStoreError::Rule)?;
        source::new_state(stale_after_secs).map_err(SourceStoreError::Rule)?;
        if !KINDS.contains(&kind) {
            return Err(SourceStoreError::BadKind);
        }
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "INSERT INTO acquisition_sources (code, kind, stale_after_secs, registered_by, registered_at)
                 VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT (code) DO NOTHING
                 RETURNING id, code, kind, registered_at, stale_after_secs,
                           consecutive_failures, last_success_at, last_report_at",
                &[&code, &kind, &stale_after_secs, &by, &now],
            )
            .await
            .map_err(unavailable)?
            .ok_or(SourceStoreError::Duplicate)?;
        from_row(&row, now)
    }

    pub async fn list(&self, now: i64) -> Result<Vec<SourceRecord>, SourceStoreError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT id, code, kind, registered_at, stale_after_secs,
                        consecutive_failures, last_success_at, last_report_at
                   FROM acquisition_sources ORDER BY code",
                &[],
            )
            .await
            .map_err(unavailable)?;
        rows.iter().map(|r| from_row(r, now)).collect()
    }

    /// Record one outcome for a source and return its health after the report.
    pub async fn report(
        &self,
        id: i64,
        outcome: Outcome,
        by: i64,
        detail: &str,
        now: i64,
    ) -> Result<SourceRecord, SourceStoreError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        let row = tx
            .query_opt(
                "SELECT id, code, kind, registered_at, stale_after_secs,
                        consecutive_failures, last_success_at, last_report_at
                   FROM acquisition_sources WHERE id = $1 FOR UPDATE",
                &[&id],
            )
            .await
            .map_err(unavailable)?
            .ok_or(SourceStoreError::NotFound)?;
        let current = from_row(&row, now)?;
        let next = source::record(&current.state, outcome, now).map_err(SourceStoreError::Rule)?;
        let label = match outcome {
            Outcome::Success => "success",
            Outcome::Failure => "failure",
        };
        let failures = i32::try_from(next.consecutive_failures).unwrap_or(i32::MAX);
        tx.execute(
            "UPDATE acquisition_sources
                SET consecutive_failures = $2, last_success_at = $3, last_report_at = $4
              WHERE id = $1",
            &[&id, &failures, &next.last_success_at, &next.last_report_at],
        )
        .await
        .map_err(unavailable)?;
        tx.execute(
            "INSERT INTO acquisition_outcomes (source_id, outcome, reported_at, detail, reported_by)
             VALUES ($1, $2, $3, $4, $5)",
            &[&id, &label, &now, &detail, &by],
        )
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(SourceRecord {
            state: next.clone(),
            health: source::health(&next, now),
            ..current
        })
    }

    pub async fn review_license(
        &self,
        source_id: i64,
        dataset_code: &str,
        license_ref: &str,
        evidence_ref: &str,
        status: &str,
        reviewed_by: i64,
        now: i64,
    ) -> Result<LicenseReviewRecord, SourceStoreError> {
        if !(3..=64).contains(&dataset_code.len())
            || !dataset_code
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            || !(3..=256).contains(&license_ref.trim().len())
            || !(3..=1000).contains(&evidence_ref.trim().len())
            || !matches!(status, "approved" | "revoked")
        {
            return Err(SourceStoreError::BadLicense);
        }
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        let registered_by: i64 = tx
            .query_opt(
                "SELECT registered_by FROM acquisition_sources WHERE id = $1 FOR UPDATE",
                &[&source_id],
            )
            .await
            .map_err(unavailable)?
            .ok_or(SourceStoreError::NotFound)?
            .get(0);
        if registered_by == reviewed_by {
            return Err(SourceStoreError::Conflict);
        }
        let row = tx
            .query_one(
                "INSERT INTO acquisition_source_license_reviews
                    (source_id, dataset_code, license_ref, evidence_ref, status, reviewed_by, reviewed_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)
                 RETURNING id",
                &[
                    &source_id,
                    &dataset_code,
                    &license_ref.trim(),
                    &evidence_ref.trim(),
                    &status,
                    &reviewed_by,
                    &now,
                ],
            )
            .await
            .map_err(|error| {
                if error.code() == Some(&tokio_postgres::error::SqlState::RAISE_EXCEPTION) {
                    SourceStoreError::Conflict
                } else {
                    unavailable(error)
                }
            })?;
        tx.commit().await.map_err(unavailable)?;
        Ok(LicenseReviewRecord {
            id: row.get(0),
            source_id,
            dataset_code: dataset_code.to_string(),
            license_ref: license_ref.trim().to_string(),
            evidence_ref: evidence_ref.trim().to_string(),
            status: status.to_string(),
            reviewed_by,
            reviewed_at: now,
        })
    }
}
