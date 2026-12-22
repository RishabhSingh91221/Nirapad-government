//! JALVAYU-ANUMAN — climate exposure with uncertainty carried to every output.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClimateProjection {
    pub unit_id: i64,
    pub scenario: String, // e.g. ssp245
    pub horizon_year: i32,
    pub exposure_index: f64,
    /// Uncertainty band half-width (always present).
    pub uncertainty: f64,
}

/// Exposure must always publish with uncertainty; reject if missing.
pub fn project(
    unit_id: i64,
    scenario: &str,
    horizon_year: i32,
    exposure_index: f64,
    uncertainty: f64,
) -> Option<ClimateProjection> {
    if !uncertainty.is_finite()
        || uncertainty < 0.0
        || !(0.0..=1.0).contains(&exposure_index)
    {
        return None;
    }
    Some(ClimateProjection {
        unit_id,
        scenario: scenario.into(),
        horizon_year,
        exposure_index,
        uncertainty,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_uncertainty() {
        assert!(project(1, "ssp245", 2050, 0.6, 0.1).is_some());
        assert!(project(1, "ssp245", 2050, 0.6, -0.1).is_none());
        assert!(project(1, "ssp245", 2050, 1.5, 0.1).is_none());
    }
}
