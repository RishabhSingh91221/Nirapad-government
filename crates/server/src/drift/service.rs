//! Drift service: two-person baseline approval, fingerprint comparison, and incidents on drift.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::incidents::{IncidentService, Severity};

/// SHA-256 of a configuration value, lowercase hex. The value itself is never stored.
pub fn fingerprint(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

pub fn fingerprints(values: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    values
        .iter()
        .map(|(k, v)| (k.clone(), fingerprint(v)))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftKind {
    Changed,
    Missing,
    Unexpected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriftFinding {
    pub key: String,
    pub kind: DriftKind,
}

/// Compares fingerprint maps. Output is ordered by key, so results are deterministic.
pub fn diff(
    baseline: &BTreeMap<String, String>,
    running: &BTreeMap<String, String>,
) -> Vec<DriftFinding> {
    let mut out = Vec::new();
    for (key, expected) in baseline {
        match running.get(key) {
            None => out.push(DriftFinding {
                key: key.clone(),
                kind: DriftKind::Missing,
            }),
            Some(actual) if actual != expected => out.push(DriftFinding {
                key: key.clone(),
                kind: DriftKind::Changed,
            }),
            Some(_) => {}
        }
    }
    for key in running.keys() {
        if !baseline.contains_key(key) {
            out.push(DriftFinding {
                key: key.clone(),
                kind: DriftKind::Unexpected,
            });
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Baseline {
    pub id: i64,
    pub environment: String,
    pub status: String,
    pub proposed_by: i64,
    pub approved_by: Option<i64>,
    pub entries: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DriftReport {
    pub check_id: i64,
    pub environment: String,
    pub baseline_id: i64,
    pub ok: bool,
    pub findings: Vec<DriftFinding>,
    pub incident_id: Option<i64>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DriftError {
    #[error("environment is required")]
    EmptyEnvironment,
    #[error("baseline has no entries")]
    EmptyBaseline,
    #[error("not found")]
    NotFound,
    #[error("baseline is not awaiting approval")]
    NotPending,
    #[error("approver must differ from the proposer")]
    SameApprover,
    #[error("no approved baseline for this environment")]
    NoBaseline,
    #[error("store unavailable")]
    Unavailable,
}

/// Everything one check writes, bundled so the store signature stays small.
pub struct NewCheck<'a> {
    pub environment: &'a str,
    pub baseline_id: i64,
    pub ok: bool,
    pub findings: &'a [DriftFinding],
    pub incident_id: Option<i64>,
    pub checked_by: i64,
    pub at: i64,
}

#[async_trait]
pub trait DriftStore: Send + Sync {
    async fn propose(
        &self,
        environment: &str,
        entries: &BTreeMap<String, String>,
        proposed_by: i64,
        at: i64,
    ) -> Result<Baseline, DriftError>;
    async fn get(&self, id: i64) -> Result<Baseline, DriftError>;
    /// Marks the proposal approved and supersedes the previous approved baseline, atomically.
    async fn approve(&self, id: i64, approved_by: i64, at: i64) -> Result<Baseline, DriftError>;
    async fn approved(&self, environment: &str) -> Result<Option<Baseline>, DriftError>;
    async fn record_check(&self, check: NewCheck<'_>) -> Result<i64, DriftError>;
    async fn checks(&self, environment: &str, limit: i64) -> Result<Vec<DriftReport>, DriftError>;
}

#[derive(Clone)]
pub struct DriftService {
    store: Arc<dyn DriftStore>,
    incidents: IncidentService,
}

impl DriftService {
    pub fn new(store: Arc<dyn DriftStore>, incidents: IncidentService) -> Self {
        Self { store, incidents }
    }

    /// Stores fingerprints of the proposed configuration. Values are not kept.
    pub async fn propose(
        &self,
        environment: &str,
        values: BTreeMap<String, String>,
        proposed_by: i64,
        at: i64,
    ) -> Result<Baseline, DriftError> {
        let env = environment.trim();
        if env.is_empty() {
            return Err(DriftError::EmptyEnvironment);
        }
        if values.is_empty() {
            return Err(DriftError::EmptyBaseline);
        }
        self.store
            .propose(env, &fingerprints(&values), proposed_by, at)
            .await
    }

    /// Two-person rule: the approver must not be the proposer.
    pub async fn approve(&self, id: i64, approver: i64, at: i64) -> Result<Baseline, DriftError> {
        let baseline = self.store.get(id).await?;
        if baseline.status != "proposed" {
            return Err(DriftError::NotPending);
        }
        if baseline.proposed_by == approver {
            return Err(DriftError::SameApprover);
        }
        self.store.approve(id, approver, at).await
    }

    /// Compares the running configuration with the approved baseline. Any finding opens a
    /// high-severity incident and is kept in the append-only check record.
    pub async fn check(
        &self,
        environment: &str,
        running: BTreeMap<String, String>,
        checked_by: i64,
        at: i64,
    ) -> Result<DriftReport, DriftError> {
        let env = environment.trim();
        if env.is_empty() {
            return Err(DriftError::EmptyEnvironment);
        }
        let baseline = self
            .store
            .approved(env)
            .await?
            .ok_or(DriftError::NoBaseline)?;
        let findings = diff(&baseline.entries, &fingerprints(&running));
        let ok = findings.is_empty();
        let incident_id = if ok {
            None
        } else {
            let title = format!(
                "Configuration drift in {env}: {} finding(s)",
                findings.len()
            );
            let incident = self
                .incidents
                .open(&title, Severity::High, checked_by, checked_by, at)
                .await
                .map_err(|_| DriftError::Unavailable)?;
            Some(incident.id)
        };
        let check_id = self
            .store
            .record_check(NewCheck {
                environment: env,
                baseline_id: baseline.id,
                ok,
                findings: &findings,
                incident_id,
                checked_by,
                at,
            })
            .await?;
        Ok(DriftReport {
            check_id,
            environment: env.to_string(),
            baseline_id: baseline.id,
            ok,
            findings,
            incident_id,
        })
    }

    pub async fn checks(
        &self,
        environment: &str,
        limit: i64,
    ) -> Result<Vec<DriftReport>, DriftError> {
        self.store
            .checks(environment.trim(), limit.clamp(1, 200))
            .await
    }
}

/// In-memory store with the same rules as the Postgres store. Used by unit tests.
#[derive(Default)]
pub struct MemoryDriftStore {
    inner: Mutex<MemoryState>,
}

#[derive(Default)]
struct MemoryState {
    baselines: Vec<Baseline>,
    checks: Vec<DriftReport>,
}

fn lock(m: &Mutex<MemoryState>) -> Result<std::sync::MutexGuard<'_, MemoryState>, DriftError> {
    m.lock().map_err(|_| DriftError::Unavailable)
}

#[async_trait]
impl DriftStore for MemoryDriftStore {
    async fn propose(
        &self,
        environment: &str,
        entries: &BTreeMap<String, String>,
        proposed_by: i64,
        _at: i64,
    ) -> Result<Baseline, DriftError> {
        let mut s = lock(&self.inner)?;
        let baseline = Baseline {
            id: s.baselines.len() as i64 + 1,
            environment: environment.to_string(),
            status: "proposed".into(),
            proposed_by,
            approved_by: None,
            entries: entries.clone(),
        };
        s.baselines.push(baseline.clone());
        Ok(baseline)
    }

    async fn get(&self, id: i64) -> Result<Baseline, DriftError> {
        let s = lock(&self.inner)?;
        s.baselines
            .iter()
            .find(|b| b.id == id)
            .cloned()
            .ok_or(DriftError::NotFound)
    }

    async fn approve(&self, id: i64, approved_by: i64, _at: i64) -> Result<Baseline, DriftError> {
        let mut s = lock(&self.inner)?;
        let idx = s
            .baselines
            .iter()
            .position(|b| b.id == id)
            .ok_or(DriftError::NotFound)?;
        if s.baselines[idx].status != "proposed" {
            return Err(DriftError::NotPending);
        }
        let env = s.baselines[idx].environment.clone();
        for b in s.baselines.iter_mut() {
            if b.environment == env && b.status == "approved" {
                b.status = "superseded".into();
            }
        }
        s.baselines[idx].status = "approved".into();
        s.baselines[idx].approved_by = Some(approved_by);
        Ok(s.baselines[idx].clone())
    }

    async fn approved(&self, environment: &str) -> Result<Option<Baseline>, DriftError> {
        let s = lock(&self.inner)?;
        Ok(s.baselines
            .iter()
            .find(|b| b.environment == environment && b.status == "approved")
            .cloned())
    }

    async fn record_check(&self, check: NewCheck<'_>) -> Result<i64, DriftError> {
        let mut s = lock(&self.inner)?;
        let id = s.checks.len() as i64 + 1;
        s.checks.push(DriftReport {
            check_id: id,
            environment: check.environment.to_string(),
            baseline_id: check.baseline_id,
            ok: check.ok,
            findings: check.findings.to_vec(),
            incident_id: check.incident_id,
        });
        Ok(id)
    }

    async fn checks(&self, environment: &str, limit: i64) -> Result<Vec<DriftReport>, DriftError> {
        let s = lock(&self.inner)?;
        Ok(s.checks
            .iter()
            .rev()
            .filter(|c| c.environment == environment)
            .take(limit as usize)
            .cloned()
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::incidents::MemoryIncidentStore;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn service() -> (DriftService, IncidentService) {
        let incidents = IncidentService::new(Arc::new(MemoryIncidentStore::default()));
        let drift = DriftService::new(Arc::new(MemoryDriftStore::default()), incidents.clone());
        (drift, incidents)
    }

    #[test]
    fn fingerprint_hides_the_value() {
        let fp = fingerprint("super-secret-token");
        assert_eq!(fp.len(), 64);
        assert!(!fp.contains("super-secret"));
        assert_eq!(fp, fingerprint("super-secret-token"));
        assert_ne!(fp, fingerprint("other"));
    }

    #[test]
    fn diff_reports_changed_missing_and_unexpected_in_key_order() {
        let base = fingerprints(&map(&[("db.pool", "10"), ("tls", "on"), ("log", "info")]));
        let run = fingerprints(&map(&[("db.pool", "20"), ("log", "info"), ("debug", "1")]));
        let findings = diff(&base, &run);
        assert_eq!(
            findings,
            vec![
                DriftFinding {
                    key: "db.pool".into(),
                    kind: DriftKind::Changed
                },
                DriftFinding {
                    key: "tls".into(),
                    kind: DriftKind::Missing
                },
                DriftFinding {
                    key: "debug".into(),
                    kind: DriftKind::Unexpected
                },
            ]
        );
    }

    #[test]
    fn identical_configuration_has_no_findings() {
        let base = fingerprints(&map(&[("a", "1"), ("b", "2")]));
        assert!(diff(&base, &base.clone()).is_empty());
    }

    #[tokio::test]
    async fn proposer_cannot_approve_their_own_baseline() {
        let (drift, _) = service();
        let b = drift
            .propose("pilot", map(&[("tls", "on")]), 1, 10)
            .await
            .unwrap();
        assert_eq!(
            drift.approve(b.id, 1, 11).await,
            Err(DriftError::SameApprover)
        );
        let approved = drift.approve(b.id, 2, 12).await.unwrap();
        assert_eq!(approved.status, "approved");
        assert_eq!(approved.approved_by, Some(2));
        assert_eq!(
            drift.approve(b.id, 3, 13).await,
            Err(DriftError::NotPending)
        );
    }

    #[tokio::test]
    async fn check_without_approved_baseline_is_refused() {
        let (drift, _) = service();
        assert_eq!(
            drift.check("nobody", map(&[("a", "1")]), 1, 1).await,
            Err(DriftError::NoBaseline)
        );
    }

    #[tokio::test]
    async fn matching_configuration_passes_without_an_incident() {
        let (drift, _) = service();
        let b = drift
            .propose("pilot", map(&[("tls", "on")]), 1, 1)
            .await
            .unwrap();
        drift.approve(b.id, 2, 2).await.unwrap();
        let report = drift
            .check("pilot", map(&[("tls", "on")]), 2, 3)
            .await
            .unwrap();
        assert!(report.ok);
        assert!(report.incident_id.is_none());
    }

    #[tokio::test]
    async fn drift_opens_a_high_severity_incident() {
        let (drift, incidents) = service();
        let b = drift
            .propose("pilot", map(&[("tls", "on"), ("pool", "10")]), 1, 1)
            .await
            .unwrap();
        drift.approve(b.id, 2, 2).await.unwrap();
        let report = drift
            .check("pilot", map(&[("tls", "off"), ("pool", "10")]), 2, 3)
            .await
            .unwrap();
        assert!(!report.ok);
        assert_eq!(
            report.findings,
            vec![DriftFinding {
                key: "tls".into(),
                kind: DriftKind::Changed
            }]
        );
        let incident = incidents.get(report.incident_id.unwrap()).await.unwrap();
        assert_eq!(incident.severity, Severity::High);
        assert!(incident.title.contains("pilot"));
    }

    #[tokio::test]
    async fn new_approval_supersedes_the_previous_baseline() {
        let (drift, _) = service();
        let first = drift
            .propose("pilot", map(&[("a", "1")]), 1, 1)
            .await
            .unwrap();
        drift.approve(first.id, 2, 2).await.unwrap();
        let second = drift
            .propose("pilot", map(&[("a", "2")]), 1, 3)
            .await
            .unwrap();
        drift.approve(second.id, 2, 4).await.unwrap();
        let report = drift
            .check("pilot", map(&[("a", "2")]), 2, 5)
            .await
            .unwrap();
        assert_eq!(report.baseline_id, second.id);
        assert!(report.ok);
    }

    #[tokio::test]
    async fn empty_inputs_are_refused() {
        let (drift, _) = service();
        assert_eq!(
            drift.propose("  ", map(&[("a", "1")]), 1, 1).await,
            Err(DriftError::EmptyEnvironment)
        );
        assert_eq!(
            drift.propose("pilot", BTreeMap::new(), 1, 1).await,
            Err(DriftError::EmptyBaseline)
        );
    }
}
