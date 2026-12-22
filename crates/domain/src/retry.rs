//! Backoff schedule: 5 s doubling, cap 3600 s, jitter up to quarter of delay.

#[derive(Debug, Clone)]
pub struct RetrySchedule {
    pub base_secs: u64,
    pub cap_secs: u64,
}

impl Default for RetrySchedule {
    fn default() -> Self {
        Self {
            base_secs: 5,
            cap_secs: 3600,
        }
    }
}

/// Delay in seconds for the given attempt (0-based).
/// `jitter_frac` in [0.0, 0.25] is applied as a multiplicative factor
/// drawn by the caller; this function returns the base delay before jitter.
pub fn backoff_secs(schedule: &RetrySchedule, attempt: u32) -> u64 {
    let raw = schedule.base_secs.saturating_mul(1u64 << attempt.min(20));
    raw.min(schedule.cap_secs)
}

/// Apply jitter: delay * (1 - jitter_frac + 2 * jitter_frac * u)
/// where u is in [0,1). Caller supplies the unit random.
pub fn apply_jitter(delay: u64, jitter_frac: f64, unit_random: f64) -> u64 {
    let j = jitter_frac.clamp(0.0, 0.25);
    let u = unit_random.clamp(0.0, 1.0);
    let factor = 1.0 - j + 2.0 * j * u;
    ((delay as f64) * factor).round() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubling_and_cap() {
        let s = RetrySchedule::default();
        assert_eq!(backoff_secs(&s, 0), 5);
        assert_eq!(backoff_secs(&s, 1), 10);
        assert_eq!(backoff_secs(&s, 2), 20);
        assert_eq!(backoff_secs(&s, 10), 3600); // capped
    }

    #[test]
    fn jitter_within_quarter() {
        let d = apply_jitter(100, 0.25, 0.0);
        assert!((75..=125).contains(&d));
        let d = apply_jitter(100, 0.25, 1.0);
        assert!((75..=125).contains(&d));
    }
}
