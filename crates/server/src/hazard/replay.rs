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
    #[error("event timestamps are invalid")]
    BadEventTimes,
    #[error("events are not in observed-time order")]
    EventsOutOfOrder,
    #[error("event state chain is discontinuous")]
    BrokenEventChain,
}

#[derive(Debug, Clone)]
pub struct TimedReplayEvent {
    pub from_state: String,
    pub to_state: String,
    pub level_m: f64,
    pub evidence: Value,
    pub issued_at_unix: i64,
    pub valid_at_unix: i64,
    pub observed_at_unix: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimedReplayOutcome {
    pub outcome: ReplayOutcome,
    pub lead_time_seconds: i64,
    pub observation_delay_seconds: i64,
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

/// Replays a chronologically ordered event stream and derives forecast lead time
/// (valid time minus issue time) and observation delay (observation minus valid time).
pub fn replay_timed_events(
    events: &[TimedReplayEvent],
) -> Result<Vec<TimedReplayOutcome>, ReplayError> {
    let mut outcomes = Vec::with_capacity(events.len());
    let mut previous_observed_at = None;
    let mut previous_to_state = None;

    for event in events {
        if event.issued_at_unix > event.valid_at_unix
            || event.valid_at_unix > event.observed_at_unix
        {
            return Err(ReplayError::BadEventTimes);
        }
        if previous_observed_at.is_some_and(|time| event.observed_at_unix < time) {
            return Err(ReplayError::EventsOutOfOrder);
        }
        let from_state = parse_state(&event.from_state)?;
        if previous_to_state.is_some_and(|state| state != from_state) {
            return Err(ReplayError::BrokenEventChain);
        }

        let lead_time_seconds = event
            .valid_at_unix
            .checked_sub(event.issued_at_unix)
            .ok_or(ReplayError::BadEventTimes)?;
        let observation_delay_seconds = event
            .observed_at_unix
            .checked_sub(event.valid_at_unix)
            .ok_or(ReplayError::BadEventTimes)?;
        let outcome = replay_transition(
            &event.from_state,
            &event.to_state,
            event.level_m,
            &event.evidence,
        )?;
        previous_observed_at = Some(event.observed_at_unix);
        previous_to_state = Some(parse_state(&event.to_state)?);
        outcomes.push(TimedReplayOutcome {
            outcome,
            lead_time_seconds,
            observation_delay_seconds,
        });
    }

    Ok(outcomes)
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
