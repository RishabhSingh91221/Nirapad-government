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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RainfallIntensityDurationAssessment {
    pub unit_id: i64,
    pub static_class: Susceptibility,
    pub rainfall_triggered: bool,
    pub rainfall_mm: f64,
    pub duration_hours: f64,
    pub intensity_mm_per_hour: f64,
    pub trigger_threshold_mm_per_hour: f64,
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

pub fn assess_intensity_duration(
    unit_id: i64,
    static_class: Susceptibility,
    rainfall_mm: f64,
    duration_hours: f64,
    trigger_threshold_mm_per_hour: f64,
) -> Option<RainfallIntensityDurationAssessment> {
    if unit_id <= 0
        || !rainfall_mm.is_finite()
        || rainfall_mm < 0.0
        || !duration_hours.is_finite()
        || duration_hours <= 0.0
        || !trigger_threshold_mm_per_hour.is_finite()
        || trigger_threshold_mm_per_hour <= 0.0
    {
        return None;
    }

    let intensity_mm_per_hour = rainfall_mm / duration_hours;
    if !intensity_mm_per_hour.is_finite() {
        return None;
    }

    Some(RainfallIntensityDurationAssessment {
        unit_id,
        static_class,
        rainfall_triggered: intensity_mm_per_hour >= trigger_threshold_mm_per_hour
            && matches!(
                static_class,
                Susceptibility::High | Susceptibility::VeryHigh
            ),
        rainfall_mm,
        duration_hours,
        intensity_mm_per_hour,
        trigger_threshold_mm_per_hour,
    })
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
