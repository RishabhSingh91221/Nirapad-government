//! PARIKSHA service — validation reports; blocks approval without ground truth.

use nirapad_domain::subsystems::pariksha::{
    may_approve, validate_candidate, Counts, ValidationReport,
};
use std::sync::Mutex;

pub struct ParikshaService {
    reports: Mutex<Vec<ValidationReport>>,
}

impl Default for ParikshaService {
    fn default() -> Self {
        Self {
            reports: Mutex::new(Vec::new()),
        }
    }
}

impl ParikshaService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(
        &self,
        candidate_version: i64,
        proposer_id: i64,
        producer_id: i64,
        counts: Counts,
        ground_truth: bool,
    ) -> Result<ValidationReport, nirapad_domain::subsystems::pariksha::ValidationError> {
        let report = validate_candidate(
            candidate_version,
            proposer_id,
            producer_id,
            counts,
            ground_truth,
        )?;
        self.reports.lock().expect("lock").push(report.clone());
        Ok(report)
    }

    pub fn can_approve_candidate(&self, candidate_version: i64) -> bool {
        self.reports
            .lock()
            .expect("lock")
            .iter()
            .rev()
            .find(|r| r.candidate_version == candidate_version)
            .map(may_approve)
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_without_truth() {
        let svc = ParikshaService::new();
        let r = svc
            .validate(1, 1, 2, Counts::new(0, 0, 0, 0), false)
            .unwrap();
        assert!(r.blocks_approval);
        assert!(!svc.can_approve_candidate(1));
    }
}
