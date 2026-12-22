//! BHUSKHALAN-NIGRANI — landslide susceptibility (static) + rainfall-triggered flags (dynamic).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Susceptibility {
    Low,
    Moderate,
    High,
    VeryHigh,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandslideAssessment {
    pub unit_id: i64,
    pub static_class: Susceptibility,
    pub rainfall_triggered: bool,
    pub rainfall_mm_24h: f64,
    pub trigger_threshold_mm: f64,
}

pub fn assess(
    unit_id: i64,
    static_class: Susceptibility,
    rainfall_mm_24h: f64,
    trigger_threshold_mm: f64,
) -> LandslideAssessment {
    LandslideAssessment {
        unit_id,
        static_class,
        rainfall_triggered: rainfall_mm_24h >= trigger_threshold_mm
            && matches!(
                static_class,
                Susceptibility::High | Susceptibility::VeryHigh
            ),
        rainfall_mm_24h,
        trigger_threshold_mm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_only_on_high() {
        let a = assess(1, Susceptibility::High, 100.0, 80.0);
        assert!(a.rainfall_triggered);
        let b = assess(1, Susceptibility::Low, 100.0, 80.0);
        assert!(!b.rainfall_triggered);
    }
}
