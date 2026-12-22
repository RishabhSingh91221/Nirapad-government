use async_trait::async_trait;
use nirapad_domain::hazard::{evaluate_transition, HazardState, ThresholdSet};
use std::collections::HashMap;
use std::sync::Mutex;
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct ThresholdVersion {
    pub id: i64,
    pub thresholds: ThresholdSet,
    pub status: ThresholdStatus,
    pub proposed_by: i64,
    pub approved_by: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThresholdStatus {
    Proposed,
    Approved,
    Superseded,
}

#[derive(Debug, Clone)]
pub struct UnitHazardState {
    pub unit_id: i64,
    pub state: HazardState,
    pub last_level: f64,
    pub updated_at: i64,
}

#[derive(Debug, Error, PartialEq)]
pub enum HazardServiceError {
    #[error("not found")]
    NotFound,
    #[error("proposer cannot approve")]
    ProposerExcluded,
    #[error("not proposed")]
    NotProposed,
    #[error("no approved thresholds")]
    NoApproved,
    #[error("invalid thresholds")]
    InvalidThresholds,
    #[error("store unavailable")]
    Unavailable,
}

/// Hazard persistence. Evaluation is one operation so that the read of the current state and
/// the write of the next one cannot interleave for the same unit.
#[async_trait]
pub trait HazardStore: Send + Sync {
    async fn propose_thresholds(
        &self,
        thresholds: ThresholdSet,
        proposed_by: i64,
    ) -> Result<ThresholdVersion, HazardServiceError>;
    async fn approve_thresholds(
        &self,
        id: i64,
        approver_id: i64,
    ) -> Result<ThresholdVersion, HazardServiceError>;
    async fn get_thresholds(&self, id: i64) -> Result<ThresholdVersion, HazardServiceError>;
    async fn latest_approved(&self) -> Result<Option<ThresholdVersion>, HazardServiceError>;
    async fn get_unit_state(
        &self,
        unit_id: i64,
    ) -> Result<Option<UnitHazardState>, HazardServiceError>;
    /// Lock the unit, read its current state, apply the rule with the latest approved
    /// thresholds, and append the transition with its evidence. Returns (from, to).
    async fn evaluate_and_record(
        &self,
        unit_id: i64,
        level_m: f64,
        now: i64,
    ) -> Result<(HazardState, HazardState), HazardServiceError>;
}

/// The transition rule, shared by every store.
pub fn next_state(
    current: HazardState,
    level_m: f64,
    thresholds: &ThresholdSet,
) -> Result<HazardState, HazardServiceError> {
    evaluate_transition(current, level_m, thresholds)
        .map_err(|_| HazardServiceError::InvalidThresholds)
}

#[derive(Default)]
pub struct MemoryHazardStore {
    thresholds: Mutex<Vec<ThresholdVersion>>,
    states: Mutex<HashMap<i64, UnitHazardState>>,
    next_id: Mutex<i64>,
}

impl MemoryHazardStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl HazardStore for MemoryHazardStore {
    async fn propose_thresholds(
        &self,
        thresholds: ThresholdSet,
        proposed_by: i64,
    ) -> Result<ThresholdVersion, HazardServiceError> {
        thresholds
            .validate()
            .map_err(|_| HazardServiceError::InvalidThresholds)?;
        let mut next = self.next_id.lock().expect("id lock");
        *next += 1;
        let id = *next;
        let entry = ThresholdVersion {
            id,
            thresholds: ThresholdSet {
                version: id,
                ..thresholds
            },
            status: ThresholdStatus::Proposed,
            proposed_by,
            approved_by: None,
        };
        self.thresholds.lock().expect("t lock").push(entry.clone());
        Ok(entry)
    }

    async fn approve_thresholds(
        &self,
        id: i64,
        approver_id: i64,
    ) -> Result<ThresholdVersion, HazardServiceError> {
        let mut list = self.thresholds.lock().expect("t lock");
        let entry = list
            .iter()
            .find(|e| e.id == id)
            .ok_or(HazardServiceError::NotFound)?;
        if entry.status != ThresholdStatus::Proposed {
            return Err(HazardServiceError::NotProposed);
        }
        if entry.proposed_by == approver_id {
            return Err(HazardServiceError::ProposerExcluded);
        }
        for other in list.iter_mut() {
            if other.status == ThresholdStatus::Approved {
                other.status = ThresholdStatus::Superseded;
            }
        }
        let entry = list
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or(HazardServiceError::NotFound)?;
        entry.status = ThresholdStatus::Approved;
        entry.approved_by = Some(approver_id);
        Ok(entry.clone())
    }

    async fn get_thresholds(&self, id: i64) -> Result<ThresholdVersion, HazardServiceError> {
        self.thresholds
            .lock()
            .expect("t lock")
            .iter()
            .find(|e| e.id == id)
            .cloned()
            .ok_or(HazardServiceError::NotFound)
    }

    async fn latest_approved(&self) -> Result<Option<ThresholdVersion>, HazardServiceError> {
        let list = self.thresholds.lock().expect("t lock");
        Ok(list
            .iter()
            .rev()
            .find(|e| e.status == ThresholdStatus::Approved)
            .cloned())
    }

    async fn get_unit_state(
        &self,
        unit_id: i64,
    ) -> Result<Option<UnitHazardState>, HazardServiceError> {
        Ok(self.states.lock().expect("s lock").get(&unit_id).cloned())
    }

    async fn evaluate_and_record(
        &self,
        unit_id: i64,
        level_m: f64,
        now: i64,
    ) -> Result<(HazardState, HazardState), HazardServiceError> {
        let thresholds = self
            .latest_approved()
            .await?
            .ok_or(HazardServiceError::NoApproved)?
            .thresholds;
        let mut states = self.states.lock().expect("s lock");
        let current = states
            .get(&unit_id)
            .map(|s| s.state)
            .unwrap_or(HazardState::Normal);
        let next = next_state(current, level_m, &thresholds)?;
        states.insert(
            unit_id,
            UnitHazardState {
                unit_id,
                state: next,
                last_level: level_m,
                updated_at: now,
            },
        );
        Ok((current, next))
    }
}

pub struct HazardService;

impl HazardService {
    /// Evaluate and transition unit hazard state. Returns (previous, new) state.
    pub async fn evaluate(
        store: &dyn HazardStore,
        unit_id: i64,
        level_m: f64,
        now: i64,
    ) -> Result<(HazardState, HazardState), HazardServiceError> {
        store.evaluate_and_record(unit_id, level_m, now).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts() -> ThresholdSet {
        ThresholdSet {
            version: 0,
            watch: 1.0,
            warning: 2.0,
            emergency: 3.0,
            hysteresis: 0.3,
        }
    }

    #[tokio::test]
    async fn propose_approve_evaluate() {
        let store = MemoryHazardStore::new();
        let v = store.propose_thresholds(ts(), 1).await.unwrap();
        store.approve_thresholds(v.id, 2).await.unwrap();
        let (from, to) = HazardService::evaluate(&store, 10, 2.5, 1000)
            .await
            .unwrap();
        assert_eq!(from, HazardState::Normal);
        assert_eq!(to, HazardState::Warning);
    }

    #[tokio::test]
    async fn proposer_cannot_approve() {
        let store = MemoryHazardStore::new();
        let v = store.propose_thresholds(ts(), 1).await.unwrap();
        assert_eq!(
            store.approve_thresholds(v.id, 1).await.unwrap_err(),
            HazardServiceError::ProposerExcluded
        );
    }
}
