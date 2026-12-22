use async_trait::async_trait;
use nirapad_domain::alert::{AlertState, ShadowAlert};
use nirapad_domain::approval::{require_two_person, ApprovalError, ApprovalKind};
use nirapad_domain::hazard::HazardState;
use std::collections::HashMap;
use std::sync::Mutex;
use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum AlertServiceError {
    #[error("not found")]
    NotFound,
    #[error("not pending")]
    NotPending,
    #[error("approval rule: {0}")]
    Approval(String),
    #[error("reject reason required")]
    RejectReasonRequired,
    #[error("store unavailable")]
    Unavailable,
}

/// Persistence for shadow alerts. Implemented in memory (unit tests) and in PostgreSQL (runtime).
#[async_trait]
pub trait AlertStore: Send + Sync {
    async fn create_draft(&self, alert: ShadowAlert) -> Result<ShadowAlert, AlertServiceError>;
    async fn get(&self, id: i64) -> Result<ShadowAlert, AlertServiceError>;
    /// Sets a state. Refuses `ApprovedShadow`: that state is reached only through
    /// `record_approval`, which applies the two-person rule (defect M2).
    async fn set_state(&self, id: i64, state: AlertState) -> Result<(), AlertServiceError>;
    async fn add_approver(&self, id: i64, approver_id: i64) -> Result<Vec<i64>, AlertServiceError>;
    async fn approvers(&self, id: i64) -> Result<Vec<i64>, AlertServiceError>;
    /// Atomically read the alert and its approvers, apply the two-person rule, record the
    /// approval and, when the rule is met, move the alert to approved_shadow.
    /// Concurrent callers are serialised: each sees the approvals recorded before it.
    async fn record_approval(
        &self,
        id: i64,
        approver_id: i64,
    ) -> Result<ShadowAlert, AlertServiceError>;
}

/// The two-person decision, shared by every store so the rule lives in one place.
/// Returns `PendingApproval` when the approval must be recorded and the alert stays pending
/// (first of two for an emergency), `ApprovedShadow` when this approval completes the rule,
/// and an error when the approval must not be recorded at all.
pub fn approval_step(
    alert: &ShadowAlert,
    existing: &[i64],
    approver_id: i64,
) -> Result<AlertState, AlertServiceError> {
    if alert.state != AlertState::PendingApproval {
        return Err(AlertServiceError::NotPending);
    }
    let kind = match alert.level {
        HazardState::Emergency => ApprovalKind::Emergency,
        _ => ApprovalKind::Warning,
    };
    match require_two_person(kind, alert.requester_id, existing, approver_id) {
        Ok(_) => Ok(AlertState::ApprovedShadow),
        Err(ApprovalError::InsufficientApprovers { .. }) => Ok(AlertState::PendingApproval),
        Err(e) => Err(AlertServiceError::Approval(e.to_string())),
    }
}

#[derive(Default)]
pub struct MemoryAlertStore {
    alerts: Mutex<HashMap<i64, ShadowAlert>>,
    approvals: Mutex<HashMap<i64, Vec<i64>>>,
    next_id: Mutex<i64>,
}

impl MemoryAlertStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl AlertStore for MemoryAlertStore {
    async fn create_draft(&self, mut alert: ShadowAlert) -> Result<ShadowAlert, AlertServiceError> {
        let mut next = self.next_id.lock().expect("id");
        *next += 1;
        alert.id = *next;
        alert.state = AlertState::PendingApproval;
        self.alerts
            .lock()
            .expect("a")
            .insert(alert.id, alert.clone());
        self.approvals.lock().expect("ap").insert(alert.id, vec![]);
        Ok(alert)
    }

    async fn get(&self, id: i64) -> Result<ShadowAlert, AlertServiceError> {
        self.alerts
            .lock()
            .expect("a")
            .get(&id)
            .cloned()
            .ok_or(AlertServiceError::NotFound)
    }

    async fn set_state(&self, id: i64, state: AlertState) -> Result<(), AlertServiceError> {
        if state == AlertState::ApprovedShadow {
            return Err(AlertServiceError::Approval(
                "approval must be recorded through record_approval".into(),
            ));
        }
        let mut map = self.alerts.lock().expect("a");
        let a = map.get_mut(&id).ok_or(AlertServiceError::NotFound)?;
        a.state = state;
        Ok(())
    }

    async fn add_approver(&self, id: i64, approver_id: i64) -> Result<Vec<i64>, AlertServiceError> {
        let mut map = self.approvals.lock().expect("ap");
        let list = map.get_mut(&id).ok_or(AlertServiceError::NotFound)?;
        if !list.contains(&approver_id) {
            list.push(approver_id);
        }
        Ok(list.clone())
    }

    async fn approvers(&self, id: i64) -> Result<Vec<i64>, AlertServiceError> {
        self.approvals
            .lock()
            .expect("ap")
            .get(&id)
            .cloned()
            .ok_or(AlertServiceError::NotFound)
    }

    async fn record_approval(
        &self,
        id: i64,
        approver_id: i64,
    ) -> Result<ShadowAlert, AlertServiceError> {
        // One critical section covers read, rule, record and transition.
        let mut alerts = self.alerts.lock().expect("a");
        let mut approvals = self.approvals.lock().expect("ap");
        let alert = alerts.get_mut(&id).ok_or(AlertServiceError::NotFound)?;
        let list = approvals.get_mut(&id).ok_or(AlertServiceError::NotFound)?;
        let next = approval_step(alert, list, approver_id)?;
        if !list.contains(&approver_id) {
            list.push(approver_id);
        }
        alert.state = next;
        Ok(alert.clone())
    }
}

pub struct AlertService;

impl AlertService {
    pub async fn create_draft(
        store: &dyn AlertStore,
        unit_id: i64,
        level: HazardState,
        requester_id: i64,
    ) -> Result<ShadowAlert, AlertServiceError> {
        store
            .create_draft(ShadowAlert {
                id: 0,
                unit_id,
                state: AlertState::Draft,
                requester_id,
                level,
            })
            .await
    }

    pub async fn approve(
        store: &dyn AlertStore,
        alert_id: i64,
        approver_id: i64,
    ) -> Result<ShadowAlert, AlertServiceError> {
        store.record_approval(alert_id, approver_id).await
    }

    pub async fn reject(
        store: &dyn AlertStore,
        alert_id: i64,
        approver_id: i64,
        reason: &str,
    ) -> Result<ShadowAlert, AlertServiceError> {
        if reason.trim().is_empty() {
            return Err(AlertServiceError::RejectReasonRequired);
        }
        let alert = store.get(alert_id).await?;
        if alert.state != AlertState::PendingApproval {
            return Err(AlertServiceError::NotPending);
        }
        if approver_id == alert.requester_id {
            return Err(AlertServiceError::Approval(
                "requester cannot reject own alert".into(),
            ));
        }
        store.set_state(alert_id, AlertState::Rejected).await?;
        store.get(alert_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn approved_state_cannot_be_written_directly() {
        let store = MemoryAlertStore::new();
        let a = AlertService::create_draft(&store, 1, HazardState::Emergency, 10)
            .await
            .unwrap();
        // Bypassing record_approval must fail for an EMERGENCY alert with no approvals.
        let err = store.set_state(a.id, AlertState::ApprovedShadow).await;
        assert!(matches!(err, Err(AlertServiceError::Approval(_))));
        let a = store.get(a.id).await.unwrap();
        assert_eq!(a.state, AlertState::PendingApproval);
    }

    #[tokio::test]
    async fn warning_one_approver() {
        let store = MemoryAlertStore::new();
        let a = AlertService::create_draft(&store, 1, HazardState::Warning, 10)
            .await
            .unwrap();
        let a = AlertService::approve(&store, a.id, 20).await.unwrap();
        assert_eq!(a.state, AlertState::ApprovedShadow);
    }

    #[tokio::test]
    async fn emergency_needs_two() {
        let store = MemoryAlertStore::new();
        let a = AlertService::create_draft(&store, 1, HazardState::Emergency, 10)
            .await
            .unwrap();
        let a = AlertService::approve(&store, a.id, 20).await.unwrap();
        assert_eq!(a.state, AlertState::PendingApproval); // only one so far
        let a = AlertService::approve(&store, a.id, 30).await.unwrap();
        assert_eq!(a.state, AlertState::ApprovedShadow);
    }

    #[tokio::test]
    async fn emergency_same_approver_twice_does_not_count() {
        let store = MemoryAlertStore::new();
        let a = AlertService::create_draft(&store, 1, HazardState::Emergency, 10)
            .await
            .unwrap();
        let _ = AlertService::approve(&store, a.id, 20).await.unwrap();
        // The same person cannot supply both approvals.
        assert!(AlertService::approve(&store, a.id, 20).await.is_err());
        let a = store.get(a.id).await.unwrap();
        assert_eq!(a.state, AlertState::PendingApproval);
    }

    #[tokio::test]
    async fn requester_cannot_approve() {
        let store = MemoryAlertStore::new();
        let a = AlertService::create_draft(&store, 1, HazardState::Warning, 10)
            .await
            .unwrap();
        assert!(AlertService::approve(&store, a.id, 10).await.is_err());
    }

    #[tokio::test]
    async fn reject_needs_reason() {
        let store = MemoryAlertStore::new();
        let a = AlertService::create_draft(&store, 1, HazardState::Watch, 10)
            .await
            .unwrap();
        assert_eq!(
            AlertService::reject(&store, a.id, 20, "")
                .await
                .unwrap_err(),
            AlertServiceError::RejectReasonRequired
        );
    }
}
