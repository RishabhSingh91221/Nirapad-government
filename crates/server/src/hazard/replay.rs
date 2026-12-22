//! PARIKSHA-style replay: recompute each recorded hazard transition from its stored evidence
//! (previous state, level, and the threshold set that was approved at the time) and check that
//! the recorded `to_state` is what the shared decision function produces.

use nirapad_domain::hazard::{evaluate_transition, HazardState, ThresholdSet};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum ReplayOutcome {
    Match,
    Mismatch {
        expected: HazardState,
        recorded: HazardState,
    },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ReplayError {
    #[error("unknown state label")]
    UnknownState,
    #[error("evidence is missing or malformed")]
    BadEvidence,
    #[error("threshold set cannot be evaluated")]
    BadThresholds,
}

pub fn parse_state(s: &str) -> Result<HazardState, ReplayError> {
    match s {
        "NORMAL" => Ok(HazardState::Normal),
        "WATCH" => Ok(HazardState::Watch),
        "WARNING" => Ok(HazardState::Warning),
        "EMERGENCY" => Ok(HazardState::Emergency),
        _ => Err(ReplayError::UnknownState),
    }
}

/// Recomputes one stored transition. `evidence` is the JSON written by the evaluate path:
/// `{ "threshold_version", "thresholds": ThresholdSet, "level_m" }`.
pub fn replay_transition(
    from_state: &str,
    to_state: &str,
    level_m: f64,
    evidence: &Value,
) -> Result<ReplayOutcome, ReplayError> {
    let from = parse_state(from_state)?;
    let recorded = parse_state(to_state)?;
    let thresholds: ThresholdSet = serde_json::from_value(
        evidence
            .get("thresholds")
            .cloned()
            .ok_or(ReplayError::BadEvidence)?,
    )
    .map_err(|_| ReplayError::BadEvidence)?;
    let recorded_level = evidence
        .get("level_m")
        .and_then(Value::as_f64)
        .ok_or(ReplayError::BadEvidence)?;
    if (recorded_level - level_m).abs() > f64::EPSILON {
        return Ok(ReplayOutcome::Mismatch {
            expected: from,
            recorded,
        });
    }
    let expected =
        evaluate_transition(from, level_m, &thresholds).map_err(|_| ReplayError::BadThresholds)?;
    Ok(if expected == recorded {
        ReplayOutcome::Match
    } else {
        ReplayOutcome::Mismatch { expected, recorded }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn evidence(level: f64) -> Value {
        json!({
            "threshold_version": 7,
            "thresholds": {"version": 7, "watch": 1.0, "warning": 2.0, "emergency": 3.0, "hysteresis": 0.2},
            "level_m": level,
        })
    }

    #[test]
    fn consistent_transition_replays_as_match() {
        assert_eq!(
            replay_transition("NORMAL", "WARNING", 2.5, &evidence(2.5)).unwrap(),
            ReplayOutcome::Match
        );
    }

    #[test]
    fn tampered_target_state_is_detected() {
        let out = replay_transition("NORMAL", "EMERGENCY", 2.5, &evidence(2.5)).unwrap();
        assert_eq!(
            out,
            ReplayOutcome::Mismatch {
                expected: HazardState::Warning,
                recorded: HazardState::Emergency
            }
        );
    }

    #[test]
    fn level_not_matching_evidence_is_a_mismatch() {
        let out = replay_transition("NORMAL", "WARNING", 9.9, &evidence(2.5)).unwrap();
        assert!(matches!(out, ReplayOutcome::Mismatch { .. }));
    }

    #[test]
    fn missing_thresholds_are_refused_not_guessed() {
        assert_eq!(
            replay_transition("NORMAL", "WATCH", 1.5, &json!({"level_m": 1.5})),
            Err(ReplayError::BadEvidence)
        );
        assert_eq!(
            replay_transition("BOGUS", "WATCH", 1.5, &evidence(1.5)),
            Err(ReplayError::UnknownState)
        );
    }
}
