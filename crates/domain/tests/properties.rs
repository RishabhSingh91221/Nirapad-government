//! Property tests for pure domain rules.

use nirapad_domain::retry::apply_jitter;
use nirapad_domain::version_at_least;
use proptest::prelude::*;

proptest! {
    #[test]
    fn version_is_reflexive(a in 0u32..1000, b in 0u32..1000, c in 0u32..1000) {
        let v = format!("{a}.{b}.{c}");
        prop_assert!(version_at_least(&v, &v));
    }

    #[test]
    fn numeric_versions_are_comparable_both_ways(
        a in 0u32..50, b in 0u32..50, c in 0u32..50, d in 0u32..50
    ) {
        let x = format!("{a}.{b}");
        let y = format!("{c}.{d}");
        prop_assert!(version_at_least(&x, &y) || version_at_least(&y, &x));
    }

    #[test]
    fn jitter_stays_near_the_delay(delay in 1u64..100_000, frac in 0.0f64..0.5, r in 0.0f64..1.0) {
        let j = apply_jitter(delay, frac, r) as f64;
        let lo = (delay as f64 * (1.0 - frac)).floor() - 1.0;
        let hi = (delay as f64 * (1.0 + frac)).ceil() + 1.0;
        prop_assert!(j >= lo && j <= hi);
    }
}
