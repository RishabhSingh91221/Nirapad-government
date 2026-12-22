//! PARIKSHA — model validation and historical replay.
//! Replay never writes live hazard state or alerts.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationMetrics {
    pub hit_rate: Option<f64>,
    pub false_alarm_ratio: Option<f64>,
    pub missed_events: Option<u32>,
    pub sample_size: u32,
    pub ground_truth_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    pub candidate_version: i64,
    pub metrics: ValidationMetrics,
    pub produced_by: i64,
    pub blocks_approval: bool,
}

#[derive(Debug, Error, PartialEq)]
pub enum ValidationError {
    #[error("no ground truth available")]
    NoGroundTruth,
    #[error("proposer cannot produce validation report")]
    SamePerson,
    #[error("sample too small")]
    SampleTooSmall,
}

/// Event counts from a historical replay, compared against ground truth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub hits: u32,
    pub false_alarms: u32,
    pub misses: u32,
    pub sample_size: u32,
}

impl Counts {
    pub fn new(hits: u32, false_alarms: u32, misses: u32, sample_size: u32) -> Self {
        Self {
            hits,
            false_alarms,
            misses,
            sample_size,
        }
    }
}

/// Build validation report. Without ground truth, approval of changes is blocked.
pub fn validate_candidate(
    candidate_version: i64,
    proposer_id: i64,
    producer_id: i64,
    counts: Counts,
    ground_truth: bool,
) -> Result<ValidationReport, ValidationError> {
    let Counts {
        hits,
        false_alarms,
        misses,
        sample_size,
    } = counts;
    if producer_id == proposer_id {
        return Err(ValidationError::SamePerson);
    }
    if !ground_truth {
        return Ok(ValidationReport {
            candidate_version,
            metrics: ValidationMetrics {
                hit_rate: None,
                false_alarm_ratio: None,
                missed_events: None,
                sample_size: 0,
                ground_truth_available: false,
            },
            produced_by: producer_id,
            blocks_approval: true,
        });
    }
    if sample_size < 5 {
        return Err(ValidationError::SampleTooSmall);
    }
    let hit_rate = hits as f64 / sample_size as f64;
    let far = if hits + false_alarms > 0 {
        Some(false_alarms as f64 / (hits + false_alarms) as f64)
    } else {
        None
    };
    Ok(ValidationReport {
        candidate_version,
        metrics: ValidationMetrics {
            hit_rate: Some(hit_rate),
            false_alarm_ratio: far,
            missed_events: Some(misses),
            sample_size,
            ground_truth_available: true,
        },
        produced_by: producer_id,
        blocks_approval: false,
    })
}

/// Can a candidate be approved given its validation report?
pub fn may_approve(report: &ValidationReport) -> bool {
    !report.blocks_approval && report.metrics.ground_truth_available
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_ground_truth_blocks() {
        let r = validate_candidate(1, 10, 20, Counts::new(0, 0, 0, 0), false).unwrap();
        assert!(r.blocks_approval);
        assert!(!may_approve(&r));
    }

    #[test]
    fn same_person_refused() {
        assert_eq!(
            validate_candidate(1, 10, 10, Counts::new(5, 1, 0, 10), true).unwrap_err(),
            ValidationError::SamePerson
        );
    }

    #[test]
    fn good_report_allows() {
        let r = validate_candidate(1, 10, 20, Counts::new(8, 1, 1, 10), true).unwrap();
        assert!(may_approve(&r));
        assert!((r.metrics.hit_rate.unwrap() - 0.8).abs() < 1e-9);
    }
}
