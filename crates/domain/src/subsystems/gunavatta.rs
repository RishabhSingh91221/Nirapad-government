//! GUNAVATTA — data quality and freshness. Never fills or silently corrects.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityFindingKind {
    MissingRequired,
    OutOfRange,
    SuddenJump,
    DuplicateRate,
    StaleSource,
    SensorFlag,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualityFinding {
    pub kind: QualityFindingKind,
    pub field: String,
    pub row_hint: Option<usize>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualityReport {
    pub dataset_version: i64,
    pub findings: Vec<QualityFinding>,
    pub score: f64, // 0.0 = worst, 1.0 = perfect
    pub blocks_publish: bool,
}

#[derive(Debug, Error, PartialEq)]
pub enum QualityError {
    #[error("quality below threshold and no exception")]
    BelowThreshold,
}

#[derive(Debug, Clone)]
pub struct QualityThresholds {
    pub min_score: f64,
    pub max_duplicate_rate: f64,
    pub max_stale_hours: i64,
}

impl Default for QualityThresholds {
    fn default() -> Self {
        Self {
            min_score: 0.8,
            max_duplicate_rate: 0.05,
            max_stale_hours: 72,
        }
    }
}

/// Assess quality. Does not modify values — only records findings.
/// Builds the report for one subject and says whether it blocks publication. Pure. The
/// `dataset_version` field carries the subject identifier (the upload, before a version exists).
pub fn build_report(
    subject: i64,
    findings: Vec<QualityFinding>,
    thresholds: &QualityThresholds,
    exception_recorded: bool,
) -> QualityReport {
    let penalty = 0.1 * findings.len() as f64;
    let score = (1.0 - penalty).clamp(0.0, 1.0);
    let blocks_publish = score < thresholds.min_score && !exception_recorded;
    QualityReport {
        dataset_version: subject,
        findings,
        score,
        blocks_publish,
    }
}

pub fn assess(
    dataset_version: i64,
    findings: Vec<QualityFinding>,
    thresholds: &QualityThresholds,
    exception_recorded: bool,
) -> Result<QualityReport, QualityError> {
    let report = build_report(dataset_version, findings, thresholds, exception_recorded);
    if report.blocks_publish {
        return Err(QualityError::BelowThreshold);
    }
    Ok(report)
}

/// Flag sudden jump vs previous value (not corrected).
pub fn sudden_jump(prev: f64, next: f64, max_rel: f64) -> bool {
    if prev == 0.0 {
        return next.abs() > max_rel;
    }
    ((next - prev) / prev).abs() > max_rel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_without_exception() {
        let findings = vec![
            QualityFinding {
                kind: QualityFindingKind::MissingRequired,
                field: "level_m".into(),
                row_hint: Some(1),
                message: "missing".into(),
            };
            3
        ];
        let r = assess(1, findings, &QualityThresholds::default(), false);
        assert!(matches!(r, Err(QualityError::BelowThreshold)));
    }

    #[test]
    fn exception_allows_publish() {
        let findings = vec![
            QualityFinding {
                kind: QualityFindingKind::StaleSource,
                field: "source".into(),
                row_hint: None,
                message: "stale".into(),
            };
            3
        ];
        let r = assess(1, findings, &QualityThresholds::default(), true).unwrap();
        assert!(!r.blocks_publish || r.score < 0.8);
    }

    #[test]
    fn jump_detection() {
        assert!(sudden_jump(1.0, 3.0, 0.5));
        assert!(!sudden_jump(1.0, 1.2, 0.5));
    }
}
