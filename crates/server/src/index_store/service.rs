use async_trait::async_trait;
use nirapad_domain::index::{compute_index, Component, IndexInput, IndexResult, WeightSet};
use std::sync::Mutex;
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct IndexVersion {
    pub version: i64,
    pub weights: WeightSet,
    pub status: VersionStatus,
    pub proposed_by: i64,
    pub approved_by: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionStatus {
    Proposed,
    Approved,
    Superseded,
}

#[derive(Debug, Error, PartialEq)]
pub enum IndexServiceError {
    #[error("not found")]
    NotFound,
    #[error("proposer cannot approve")]
    ProposerExcluded,
    #[error("not proposed")]
    NotProposed,
    #[error("no approved weights")]
    NoApprovedWeights,
    #[error("compute failed: {0}")]
    Compute(String),
    #[error("store unavailable")]
    Unavailable,
}

#[async_trait]
pub trait IndexStore: Send + Sync {
    async fn create_version(
        &self,
        weights: WeightSet,
        proposed_by: i64,
    ) -> Result<IndexVersion, IndexServiceError>;
    async fn approve_version(
        &self,
        version: i64,
        approver_id: i64,
    ) -> Result<IndexVersion, IndexServiceError>;
    async fn latest_approved(&self) -> Result<Option<IndexVersion>, IndexServiceError>;
}

#[derive(Default)]
pub struct MemoryIndexStore {
    inner: Mutex<Vec<IndexVersion>>,
}

impl MemoryIndexStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl IndexStore for MemoryIndexStore {
    async fn create_version(
        &self,
        weights: WeightSet,
        proposed_by: i64,
    ) -> Result<IndexVersion, IndexServiceError> {
        weights
            .validate()
            .map_err(|e| IndexServiceError::Compute(e.to_string()))?;
        let mut v = self.inner.lock().expect("index lock");
        let version = (v.len() as i64) + 1;
        let entry = IndexVersion {
            version,
            weights: WeightSet {
                version,
                weights: weights.weights,
            },
            status: VersionStatus::Proposed,
            proposed_by,
            approved_by: None,
        };
        v.push(entry.clone());
        Ok(entry)
    }

    async fn approve_version(
        &self,
        version: i64,
        approver_id: i64,
    ) -> Result<IndexVersion, IndexServiceError> {
        let mut v = self.inner.lock().expect("index lock");
        let entry = v
            .iter()
            .find(|e| e.version == version)
            .ok_or(IndexServiceError::NotFound)?;
        if entry.status != VersionStatus::Proposed {
            return Err(IndexServiceError::NotProposed);
        }
        if entry.proposed_by == approver_id {
            return Err(IndexServiceError::ProposerExcluded);
        }
        // Supersede previous approved
        for other in v.iter_mut() {
            if other.status == VersionStatus::Approved {
                other.status = VersionStatus::Superseded;
            }
        }
        let entry = v
            .iter_mut()
            .find(|e| e.version == version)
            .ok_or(IndexServiceError::NotFound)?;
        entry.status = VersionStatus::Approved;
        entry.approved_by = Some(approver_id);
        Ok(entry.clone())
    }

    async fn latest_approved(&self) -> Result<Option<IndexVersion>, IndexServiceError> {
        let v = self.inner.lock().expect("index lock");
        Ok(v.iter()
            .rev()
            .find(|e| e.status == VersionStatus::Approved)
            .cloned())
    }
}

pub struct IndexService;

impl IndexService {
    pub async fn compute(
        store: &dyn IndexStore,
        inputs: &[IndexInput],
    ) -> Result<IndexResult, IndexServiceError> {
        let weights = store
            .latest_approved()
            .await?
            .ok_or(IndexServiceError::NoApprovedWeights)?
            .weights;
        compute_index(&weights, inputs).map_err(|e| IndexServiceError::Compute(e.to_string()))
    }
}

/// Stable keys for weight JSON. Shared with the PostgreSQL store.
pub fn component_key(c: Component) -> &'static str {
    match c {
        Component::ServiceAccess => "service_access",
        Component::HazardExposure => "hazard_exposure",
        Component::EnvironmentalQuality => "environmental_quality",
        Component::AgriculturalStability => "agricultural_stability",
        Component::UrbanEnvironment => "urban_environment",
        Component::ClimateVulnerability => "climate_vulnerability",
    }
}

pub fn component_from_key(s: &str) -> Option<Component> {
    Component::ALL
        .iter()
        .copied()
        .find(|c| component_key(*c) == s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn equal_weights() -> WeightSet {
        WeightSet {
            version: 0,
            weights: [
                (Component::ServiceAccess, 1.0 / 6.0),
                (Component::HazardExposure, 1.0 / 6.0),
                (Component::EnvironmentalQuality, 1.0 / 6.0),
                (Component::AgriculturalStability, 1.0 / 6.0),
                (Component::UrbanEnvironment, 1.0 / 6.0),
                (Component::ClimateVulnerability, 1.0 / 6.0),
            ],
        }
    }

    #[tokio::test]
    async fn propose_approve_compute() {
        let store = MemoryIndexStore::new();
        let v = store.create_version(equal_weights(), 1).await.unwrap();
        store.approve_version(v.version, 2).await.unwrap();
        let inputs: Vec<_> = Component::ALL
            .iter()
            .map(|c| IndexInput {
                component: *c,
                score: Some(0.5),
            })
            .collect();
        let r = IndexService::compute(&store, &inputs).await.unwrap();
        assert_eq!(r.coverage, 6);
    }

    #[tokio::test]
    async fn proposer_cannot_approve() {
        let store = MemoryIndexStore::new();
        let v = store.create_version(equal_weights(), 1).await.unwrap();
        assert_eq!(
            store.approve_version(v.version, 1).await.unwrap_err(),
            IndexServiceError::ProposerExcluded
        );
    }
}
