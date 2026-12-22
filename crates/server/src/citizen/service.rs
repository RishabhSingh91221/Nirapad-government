use async_trait::async_trait;
use nirapad_domain::citizen::{similar_count_flags, Similarity};
use std::collections::HashMap;
use std::sync::Mutex;
use thiserror::Error;

pub(crate) const ERASED_RECOMMENDATION_BODY: &str = "";

#[derive(Debug, Clone)]
pub struct Recommendation {
    pub id: i64,
    pub user_id: i64,
    pub unit_id: i64,
    pub category: String,
    pub body: String,
    /// Days since 1970-01-01.
    pub day: i32,
    pub review_priority: bool,
    pub decision: Option<ModerationDecision>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModerationDecision {
    Accepted,
    Rejected,
}

#[derive(Debug, Error, PartialEq)]
pub enum CitizenServiceError {
    #[error("not found")]
    NotFound,
    #[error("empty body")]
    EmptyBody,
    #[error("already decided")]
    AlreadyDecided,
    #[error("store unavailable")]
    Unavailable,
}

#[async_trait]
pub trait CitizenStore: Send + Sync {
    async fn submit(&self, rec: Recommendation) -> Result<Recommendation, CitizenServiceError>;
    async fn list_for_user(&self, user_id: i64)
        -> Result<Vec<Recommendation>, CitizenServiceError>;
    async fn get(&self, id: i64) -> Result<Recommendation, CitizenServiceError>;
    async fn decide(
        &self,
        id: i64,
        decision: ModerationDecision,
    ) -> Result<Recommendation, CitizenServiceError>;
    async fn all_similar_inputs(&self) -> Result<Vec<Similarity>, CitizenServiceError>;
}

#[derive(Default)]
pub struct MemoryCitizenStore {
    inner: Mutex<Mem>,
}

#[derive(Default)]
struct Mem {
    next_id: i64,
    by_id: HashMap<i64, Recommendation>,
}

impl MemoryCitizenStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl CitizenStore for MemoryCitizenStore {
    async fn submit(&self, mut rec: Recommendation) -> Result<Recommendation, CitizenServiceError> {
        if rec.body.trim().is_empty() {
            return Err(CitizenServiceError::EmptyBody);
        }
        let mut m = self.inner.lock().expect("citizen lock");
        m.next_id += 1;
        rec.id = m.next_id;
        m.by_id.insert(rec.id, rec.clone());
        Ok(rec)
    }

    async fn list_for_user(
        &self,
        user_id: i64,
    ) -> Result<Vec<Recommendation>, CitizenServiceError> {
        let m = self.inner.lock().expect("citizen lock");
        Ok(m.by_id
            .values()
            .filter(|r| r.user_id == user_id)
            .cloned()
            .collect())
    }

    async fn get(&self, id: i64) -> Result<Recommendation, CitizenServiceError> {
        self.inner
            .lock()
            .expect("citizen lock")
            .by_id
            .get(&id)
            .cloned()
            .ok_or(CitizenServiceError::NotFound)
    }

    async fn decide(
        &self,
        id: i64,
        decision: ModerationDecision,
    ) -> Result<Recommendation, CitizenServiceError> {
        let mut m = self.inner.lock().expect("citizen lock");
        let rec = m.by_id.get_mut(&id).ok_or(CitizenServiceError::NotFound)?;
        if rec.decision.is_some() {
            return Err(CitizenServiceError::AlreadyDecided);
        }
        rec.decision = Some(decision);
        Ok(rec.clone())
    }

    async fn all_similar_inputs(&self) -> Result<Vec<Similarity>, CitizenServiceError> {
        let m = self.inner.lock().expect("citizen lock");
        Ok(m.by_id
            .values()
            .map(|r| Similarity {
                unit_id: r.unit_id,
                category: r.category.clone(),
                day: r.day,
            })
            .collect())
    }
}

pub struct CitizenService;

impl CitizenService {
    /// Submit a recommendation. Flags review_priority when ≥10 similar exist.
    /// Does not touch index, hazard, or alerts.
    pub async fn submit(
        store: &dyn CitizenStore,
        user_id: i64,
        unit_id: i64,
        category: &str,
        body: &str,
        day: i32,
    ) -> Result<Recommendation, CitizenServiceError> {
        let existing = store.all_similar_inputs().await?;
        let candidate = Similarity {
            unit_id,
            category: category.into(),
            day,
        };
        let (_count, flag) = similar_count_flags(&candidate, &existing);
        store
            .submit(Recommendation {
                id: 0,
                user_id,
                unit_id,
                category: category.into(),
                body: body.into(),
                day,
                review_priority: flag,
                decision: None,
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn submit_and_flag_at_10() {
        let store = MemoryCitizenStore::new();
        for i in 0..9 {
            CitizenService::submit(&store, 100 + i, 1, "waterlogging", "report", 50)
                .await
                .unwrap();
        }
        let r = CitizenService::submit(&store, 999, 1, "waterlogging", "tenth", 50)
            .await
            .unwrap();
        // 9 existing similar → count 9 → flag false; the 10th submission sees 9
        assert!(!r.review_priority);
        let r2 = CitizenService::submit(&store, 998, 1, "waterlogging", "eleventh", 50)
            .await
            .unwrap();
        assert!(r2.review_priority);
    }

    #[tokio::test]
    async fn empty_body_refused() {
        let store = MemoryCitizenStore::new();
        assert_eq!(
            CitizenService::submit(&store, 1, 1, "x", "  ", 1)
                .await
                .unwrap_err(),
            CitizenServiceError::EmptyBody
        );
    }

    #[tokio::test]
    async fn isolation_list_mine() {
        let store = MemoryCitizenStore::new();
        CitizenService::submit(&store, 1, 1, "a", "mine", 1)
            .await
            .unwrap();
        CitizenService::submit(&store, 2, 1, "a", "theirs", 1)
            .await
            .unwrap();
        let mine = store.list_for_user(1).await.unwrap();
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].body, "mine");
    }
}
