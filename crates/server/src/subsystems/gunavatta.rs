//! GUNAVATTA service — quality reports before publish.

use nirapad_domain::subsystems::gunavatta::{
    assess, QualityFinding, QualityReport, QualityThresholds,
};
use std::sync::Mutex;

pub struct GunavattaService {
    reports: Mutex<Vec<QualityReport>>,
}

impl Default for GunavattaService {
    fn default() -> Self {
        Self {
            reports: Mutex::new(Vec::new()),
        }
    }
}

impl GunavattaService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn assess_and_store(
        &self,
        dataset_version: i64,
        findings: Vec<QualityFinding>,
        exception: bool,
    ) -> Result<QualityReport, nirapad_domain::subsystems::gunavatta::QualityError> {
        let report = assess(
            dataset_version,
            findings,
            &QualityThresholds::default(),
            exception,
        )?;
        self.reports.lock().expect("lock").push(report.clone());
        Ok(report)
    }

    pub fn latest_for(&self, dataset_version: i64) -> Option<QualityReport> {
        self.reports
            .lock()
            .expect("lock")
            .iter()
            .rev()
            .find(|r| r.dataset_version == dataset_version)
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirapad_domain::subsystems::gunavatta::QualityFindingKind;

    #[test]
    fn stores_report() {
        let svc = GunavattaService::new();
        let r = svc
            .assess_and_store(
                1,
                vec![QualityFinding {
                    kind: QualityFindingKind::DuplicateRate,
                    field: "all".into(),
                    row_hint: None,
                    message: "2%".into(),
                }],
                false,
            )
            .unwrap();
        assert!(!r.blocks_publish);
        assert!(svc.latest_for(1).is_some());
    }
}
