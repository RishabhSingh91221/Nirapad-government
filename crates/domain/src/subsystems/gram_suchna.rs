//! GRAM-SUCHNA — village/ward profiles, small-cell suppression.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitProfile {
    pub unit_id: i64,
    pub population: u32,
    pub indicators: Vec<(String, f64)>,
}

/// Suppress indicator values when population below threshold (small-cell).
pub fn apply_small_cell(profile: &UnitProfile, min_pop: u32) -> UnitProfile {
    if profile.population >= min_pop {
        return profile.clone();
    }
    UnitProfile {
        unit_id: profile.unit_id,
        population: profile.population,
        indicators: profile
            .indicators
            .iter()
            .map(|(k, _)| (k.clone(), f64::NAN))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppresses_small_cells() {
        let p = UnitProfile {
            unit_id: 1,
            population: 5,
            indicators: vec![("rate".into(), 0.4)],
        };
        let out = apply_small_cell(&p, 10);
        assert!(out.indicators[0].1.is_nan());
    }
}
