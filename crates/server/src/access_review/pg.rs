//! PostgreSQL store for periodic access reviews (migration 0033).

use nirapad_domain::access_review::{decide, Decision, Grant, Review, ReviewError};
use thiserror::Error;

use crate::db::Db;

#[derive(Debug, Error, PartialEq)]
pub enum AccessReviewError {
    #[error("access review item not found")]
    NotFound,
    #[error("access review rule: {0}")]
    Rule(ReviewError),
    #[error("only the assigned reviewer can decide this item")]
    NotAssignedReviewer,
    #[error("store unavailable")]
    Unavailable,
}

pub struct PgAccessReviewStore {
    db: Db,
}

fn unavailable<E>(_: E) -> AccessReviewError {
    AccessReviewError::Unavailable
}

fn decision_label(d: Decision) -> &'static str {
    match d {
        Decision::Keep => "keep",
        Decision::Revoke => "revoke",
    }
}

fn parse_decision(s: &str) -> Result<Decision, AccessReviewError> {
    match s {
        "keep" => Ok(Decision::Keep),
        "revoke" => Ok(Decision::Revoke),
        _ => Err(AccessReviewError::Unavailable),
    }
}

impl PgAccessReviewStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Opens one review cycle and one item per (subject, role, scope, reviewer, due).
    /// Returns the cycle id and the item ids in input order.
    pub async fn open_cycle(
        &self,
        cycle_due_at: i64,
        items: &[(Grant, i64, i64)],
    ) -> Result<(i64, Vec<i64>), AccessReviewError> {
        let mut conn = self.db.get().await.map_err(unavailable)?;
        let tx = conn.transaction().await.map_err(unavailable)?;
        let cycle: i64 = tx
            .query_one(
                "INSERT INTO access_reviews (cycle_due_at) VALUES ($1) RETURNING id",
                &[&cycle_due_at],
            )
            .await
            .map_err(unavailable)?
            .get(0);
        let mut ids = Vec::with_capacity(items.len());
        for (grant, reviewer_id, due_at) in items {
            let id: i64 = tx
                .query_one(
                    "INSERT INTO access_review_items
                       (review_id, subject_id, role, scope, reviewer_id, due_at)
                     VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
                    &[
                        &cycle,
                        &grant
                            .subject
                            .parse::<i64>()
                            .map_err(|_| AccessReviewError::Unavailable)?,
                        &grant.role,
                        &grant.scope,
                        reviewer_id,
                        due_at,
                    ],
                )
                .await
                .map_err(unavailable)?
                .get(0);
            ids.push(id);
        }
        tx.commit().await.map_err(unavailable)?;
        Ok((cycle, ids))
    }

    /// Records a decision. The domain rule refuses self-review, repeats and late decisions;
    /// the row is locked so two decisions cannot race.
    pub async fn record_decision(
        &self,
        item_id: i64,
        reviewer_id: i64,
        decision: Decision,
        now: i64,
    ) -> Result<(), AccessReviewError> {
        let mut conn = self.db.get().await.map_err(unavailable)?;
        let tx = conn.transaction().await.map_err(unavailable)?;
        let row = tx
            .query_opt(
                "SELECT subject_id, role, scope, reviewer_id, due_at, decision, decided_at
                   FROM access_review_items WHERE id = $1 FOR UPDATE",
                &[&item_id],
            )
            .await
            .map_err(unavailable)?
            .ok_or(AccessReviewError::NotFound)?;
        let subject: i64 = row.get(0);
        let stored_reviewer: i64 = row.get(3);
        if stored_reviewer != reviewer_id {
            return Err(AccessReviewError::NotAssignedReviewer);
        }
        let mut review = Review {
            grant: Grant {
                id: item_id.to_string(),
                subject: subject.to_string(),
                role: row.get(1),
                scope: row.get(2),
            },
            reviewer: reviewer_id.to_string(),
            due_at: row.get(4),
            decision: row
                .get::<_, Option<String>>(5)
                .map(|d| parse_decision(&d))
                .transpose()?,
            decided_at: row.get(6),
        };
        decide(&mut review, decision, now).map_err(AccessReviewError::Rule)?;
        tx.execute(
            "UPDATE access_review_items SET decision = $2, decided_at = $3 WHERE id = $1",
            &[&item_id, &decision_label(decision), &now],
        )
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(())
    }

    /// Items with no decision yet, for one cycle, oldest due first.
    pub async fn open_items(
        &self,
        cycle_id: i64,
    ) -> Result<Vec<(i64, i64, String, String, i64)>, AccessReviewError> {
        let conn = self.db.get().await.map_err(unavailable)?;
        let rows = conn
            .query(
                "SELECT id, subject_id, role, scope, due_at
                   FROM access_review_items
                  WHERE review_id = $1 AND decision IS NULL
                  ORDER BY due_at, id",
                &[&cycle_id],
            )
            .await
            .map_err(unavailable)?;
        Ok(rows
            .iter()
            .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3), r.get(4)))
            .collect())
    }

    /// Undecided items past their due time at `now`, across all cycles, oldest first.
    pub async fn overdue_items(&self, now: i64) -> Result<Vec<(i64, i64, i64)>, AccessReviewError> {
        let conn = self.db.get().await.map_err(unavailable)?;
        let rows = conn
            .query(
                "SELECT id, reviewer_id, due_at
                   FROM access_review_items
                  WHERE decision IS NULL AND due_at < $1
                  ORDER BY due_at, id",
                &[&now],
            )
            .await
            .map_err(unavailable)?;
        Ok(rows
            .iter()
            .map(|r| (r.get(0), r.get(1), r.get(2)))
            .collect())
    }
}
