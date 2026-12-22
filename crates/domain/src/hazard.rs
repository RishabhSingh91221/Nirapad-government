//! Hazard state evaluation with hysteresis.
//! States: Normal -> Watch -> Warning -> Emergency (and reverse with hysteresis band).

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HazardState {
    Normal = 0,
    Watch = 1,
    Warning = 2,
    Emergency = 3,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThresholdSet {
    pub version: i64,
    /// Level (e.g. water level in metres) that crosses into each state.
    pub watch: f64,
    pub warning: f64,
    pub emergency: f64,
    /// Hysteresis band: must fall this far below the threshold to drop a state.
    pub hysteresis: f64,
}

impl ThresholdSet {
    pub fn validate(&self) -> Result<(), HazardError> {
        if self.watch >= self.warning || self.warning >= self.emergency {
            return Err(HazardError::NonIncreasingThresholds);
        }
        if self.hysteresis < 0.0 {
            return Err(HazardError::NegativeHysteresis);
        }
        Ok(())
    }
}

#[derive(Debug, Error, PartialEq)]
pub enum HazardError {
    #[error("thresholds must be strictly increasing")]
    NonIncreasingThresholds,
    #[error("hysteresis must be non-negative")]
    NegativeHysteresis,
}

#[derive(Debug, Clone, Copy)]
pub struct Hysteresis;

/// Evaluate next state given current state, observed level, and thresholds.
/// Rising uses the raw thresholds; falling requires the level to drop by
/// `hysteresis` below the threshold of the current state.
pub fn evaluate_transition(
    current: HazardState,
    level: f64,
    thresholds: &ThresholdSet,
) -> Result<HazardState, HazardError> {
    thresholds.validate()?;

    let candidate = if level >= thresholds.emergency {
        HazardState::Emergency
    } else if level >= thresholds.warning {
        HazardState::Warning
    } else if level >= thresholds.watch {
        HazardState::Watch
    } else {
        HazardState::Normal
    };

    // Rising or equal rank: take candidate.
    if candidate >= current {
        return Ok(candidate);
    }

    // Falling: require hysteresis.
    let drop_below = match current {
        HazardState::Emergency => thresholds.emergency - thresholds.hysteresis,
        HazardState::Warning => thresholds.warning - thresholds.hysteresis,
        HazardState::Watch => thresholds.watch - thresholds.hysteresis,
        HazardState::Normal => f64::NEG_INFINITY,
    };

    if level < drop_below {
        Ok(candidate)
    } else {
        // Held in current state.
        Ok(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts() -> ThresholdSet {
        ThresholdSet {
            version: 1,
            watch: 1.0,
            warning: 2.0,
            emergency: 3.0,
            hysteresis: 0.3,
        }
    }

    #[test]
    fn rising() {
        assert_eq!(
            evaluate_transition(HazardState::Normal, 1.5, &ts()).unwrap(),
            HazardState::Watch
        );
        assert_eq!(
            evaluate_transition(HazardState::Watch, 2.5, &ts()).unwrap(),
            HazardState::Warning
        );
        assert_eq!(
            evaluate_transition(HazardState::Warning, 3.5, &ts()).unwrap(),
            HazardState::Emergency
        );
    }

    #[test]
    fn held_by_hysteresis() {
        // Level 2.8 is below emergency (3.0) but not below 3.0 - 0.3 = 2.7
        assert_eq!(
            evaluate_transition(HazardState::Emergency, 2.8, &ts()).unwrap(),
            HazardState::Emergency
        );
    }

    #[test]
    fn dropped_after_hysteresis() {
        assert_eq!(
            evaluate_transition(HazardState::Emergency, 2.6, &ts()).unwrap(),
            HazardState::Warning
        );
    }

    #[test]
    fn non_increasing_refused() {
        let bad = ThresholdSet {
            version: 1,
            watch: 2.0,
            warning: 1.0,
            emergency: 3.0,
            hysteresis: 0.1,
        };
        assert_eq!(bad.validate(), Err(HazardError::NonIncreasingThresholds));
    }
}
