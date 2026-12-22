//! Acquisition source health (v8 ingest). Pure rules.
//!
//! Health is derived from the outcome history and the staleness window. Repeated failures make a
//! source Failing even if it succeeded long ago, because a source that keeps failing is not
//! healthy whatever its last success was.

use thiserror::Error;

/// Consecutive failures that make a source Failing.
pub const FAILURE_THRESHOLD: u32 = 3;
pub const MIN_STALE_SECS: i64 = 60;
pub const MAX_STALE_SECS: i64 = 31_536_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    NeverReported,
    Healthy,
    Stale,
    Failing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceState {
    pub stale_after_secs: i64,
    pub consecutive_failures: u32,
    pub last_success_at: Option<i64>,
    pub last_report_at: Option<i64>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SourceError {
    #[error("source code must be 3 to 64 characters: lowercase letters, digits and underscore")]
    BadCode,
    #[error("staleness window must be between 60 seconds and one year")]
    BadWindow,
    #[error("report time is earlier than the last report")]
    TimeReversed,
}

pub fn validate_code(code: &str) -> Result<(), SourceError> {
    let ok = (3..=64).contains(&code.len())
        && code
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if ok {
        Ok(())
    } else {
        Err(SourceError::BadCode)
    }
}

pub fn new_state(stale_after_secs: i64) -> Result<SourceState, SourceError> {
    if !(MIN_STALE_SECS..=MAX_STALE_SECS).contains(&stale_after_secs) {
        return Err(SourceError::BadWindow);
    }
    Ok(SourceState {
        stale_after_secs,
        consecutive_failures: 0,
        last_success_at: None,
        last_report_at: None,
    })
}

/// Apply one reported outcome. Reports must not go back in time.
pub fn record(state: &SourceState, outcome: Outcome, at: i64) -> Result<SourceState, SourceError> {
    if state.last_report_at.is_some_and(|last| at < last) {
        return Err(SourceError::TimeReversed);
    }
    let mut next = state.clone();
    match outcome {
        Outcome::Success => {
            next.consecutive_failures = 0;
            next.last_success_at = Some(at);
        }
        Outcome::Failure => {
            next.consecutive_failures = next.consecutive_failures.saturating_add(1);
        }
    }
    next.last_report_at = Some(at);
    Ok(next)
}

pub fn health(state: &SourceState, now: i64) -> Health {
    if state.consecutive_failures >= FAILURE_THRESHOLD {
        return Health::Failing;
    }
    match state.last_success_at {
        None => Health::NeverReported,
        Some(t) if now.saturating_sub(t) > state.stale_after_secs => Health::Stale,
        Some(_) => Health::Healthy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> SourceState {
        new_state(3_600).expect("window")
    }

    #[test]
    fn never_reported_until_a_success() {
        assert_eq!(health(&fresh(), 1_000), Health::NeverReported);
    }

    #[test]
    fn success_is_healthy_then_stale_after_window() {
        let s = record(&fresh(), Outcome::Success, 1_000).expect("ok");
        assert_eq!(health(&s, 1_000 + 3_600), Health::Healthy);
        assert_eq!(health(&s, 1_000 + 3_601), Health::Stale);
    }

    #[test]
    fn three_failures_are_failing_even_after_a_recent_success() {
        let mut s = record(&fresh(), Outcome::Success, 1_000).expect("ok");
        for t in 1_001..=1_003 {
            s = record(&s, Outcome::Failure, t).expect("ok");
        }
        assert_eq!(health(&s, 1_004), Health::Failing);
    }

    #[test]
    fn success_clears_failures() {
        let mut s = fresh();
        for t in 1..=3 {
            s = record(&s, Outcome::Failure, t).expect("ok");
        }
        s = record(&s, Outcome::Success, 4).expect("ok");
        assert_eq!(s.consecutive_failures, 0);
        assert_eq!(health(&s, 5), Health::Healthy);
    }

    #[test]
    fn time_must_not_go_backwards() {
        let s = record(&fresh(), Outcome::Success, 100).expect("ok");
        assert_eq!(
            record(&s, Outcome::Failure, 99),
            Err(SourceError::TimeReversed)
        );
    }

    #[test]
    fn window_and_code_bounds() {
        assert_eq!(new_state(59), Err(SourceError::BadWindow));
        assert!(new_state(MAX_STALE_SECS).is_ok());
        assert_eq!(validate_code("ab"), Err(SourceError::BadCode));
        assert_eq!(validate_code("River Gauges"), Err(SourceError::BadCode));
        assert!(validate_code("river_gauge_01").is_ok());
    }
}
