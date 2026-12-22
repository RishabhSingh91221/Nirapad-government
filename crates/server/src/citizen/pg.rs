//! PostgreSQL citizen store (`recommendations`, migration 0007).

use async_trait::async_trait;
use nirapad_domain::citizen::Similarity;
use tokio_postgres::error::SqlState;

use super::service::{CitizenServiceError, CitizenStore, ModerationDecision, Recommendation};
use crate::db::Db;

pub struct PgCitizenStore {
    db: Db,
}

impl PgCitizenStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, CitizenServiceError> {
        self.db
            .get()
            .await
            .map_err(|_| CitizenServiceError::Unavailable)
    }
}

fn decision_str(d: ModerationDecision) -> &'static str {
    match d {
        ModerationDecision::Accepted => "accepted",
        ModerationDecision::Rejected => "rejected",
    }
}

fn parse_decision(s: Option<&str>) -> Result<Option<ModerationDecision>, CitizenServiceError> {
    match s {
        None => Ok(None),
        Some("accepted") => Ok(Some(ModerationDecision::Accepted)),
        Some("rejected") => Ok(Some(ModerationDecision::Rejected)),
        Some(_) => Err(CitizenServiceError::Unavailable),
    }
}

fn from_row(r: &tokio_postgres::Row) -> Result<Recommendation, CitizenServiceError> {
    Ok(Recommendation {
        id: r.get("id"),
        user_id: r.get("user_id"),
        unit_id: r.get("unit_id"),
        category: r.get("category"),
        body: r.get("body"),
        day: r.get("day"),
        review_priority: r.get("review_priority"),
        decision: parse_decision(r.get::<_, Option<&str>>("decision"))?,
    })
}

const COLS: &str = "id, user_id, unit_id, category, body, day, review_priority, decision";

#[async_trait]
impl CitizenStore for PgCitizenStore {
    async fn submit(&self, rec: Recommendation) -> Result<Recommendation, CitizenServiceError> {
        if rec.body.trim().is_empty() {
            return Err(CitizenServiceError::EmptyBody);
        }
        let c = self.conn().await?;
        let row = c
            .query_one(
                "INSERT INTO recommendations (user_id, unit_id, category, body, day, review_priority)
                 VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
                &[&rec.user_id, &rec.unit_id, &rec.category, &rec.body, &rec.day, &rec.review_priority],
            )
            .await
            .map_err(|e| match e.code() {
                Some(c) if *c == SqlState::FOREIGN_KEY_VIOLATION => CitizenServiceError::NotFound,
                _ => CitizenServiceError::Unavailable,
            })?;
        self.get(row.get(0)).await
    }

    async fn list_for_user(
        &self,
        user_id: i64,
    ) -> Result<Vec<Recommendation>, CitizenServiceError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                &format!("SELECT {COLS} FROM recommendations WHERE user_id = $1 ORDER BY id"),
                &[&user_id],
            )
            .await
            .map_err(|_| CitizenServiceError::Unavailable)?;
        rows.iter().map(from_row).collect()
    }

    async fn get(&self, id: i64) -> Result<Recommendation, CitizenServiceError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!("SELECT {COLS} FROM recommendations WHERE id = $1"),
                &[&id],
            )
            .await
            .map_err(|_| CitizenServiceError::Unavailable)?
            .ok_or(CitizenServiceError::NotFound)?;
        from_row(&row)
    }

    async fn decide(
        &self,
        id: i64,
        decision: ModerationDecision,
    ) -> Result<Recommendation, CitizenServiceError> {
        let c = self.conn().await?;
        // Only the first decision succeeds: the update requires decision IS NULL.
        let n = c
            .execute(
                "UPDATE recommendations SET decision = $2 WHERE id = $1 AND decision IS NULL",
                &[&id, &decision_str(decision)],
            )
            .await
            .map_err(|_| CitizenServiceError::Unavailable)?;
        if n == 0 {
            self.get(id).await?;
            return Err(CitizenServiceError::AlreadyDecided);
        }
        self.get(id).await
    }

    async fn all_similar_inputs(&self) -> Result<Vec<Similarity>, CitizenServiceError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT unit_id, category, day FROM recommendations WHERE body <> $1",
                &[&super::service::ERASED_RECOMMENDATION_BODY],
            )
            .await
            .map_err(|_| CitizenServiceError::Unavailable)?;
        Ok(rows
            .iter()
            .map(|r| Similarity {
                unit_id: r.get(0),
                category: r.get(1),
                day: r.get(2),
            })
            .collect())
    }
}
