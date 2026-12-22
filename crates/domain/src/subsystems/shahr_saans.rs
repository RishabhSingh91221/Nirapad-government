//! SHAHR-SAANS — urban heat, verified waterlogging, air quality.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UrbanObservation {
    pub unit_id: i64,
    pub heat_index_c: Option<f64>,
    pub waterlogging_verified: bool,
    pub aqi: Option<u32>,
    pub observed_at_unix: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UrbanStress {
    None,
    Moderate,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UrbanIndicator {
    Heat,
    Waterlogging,
    AirQuality,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UrbanAssessment {
    /// Stress category derived only from indicators with available evidence.
    /// No category is returned when every indicator is unavailable.
    pub stress: Option<UrbanStress>,
    pub observed_indicators: Vec<UrbanIndicator>,
    pub unavailable_indicators: Vec<UrbanIndicator>,
}

pub fn assess(obs: &UrbanObservation) -> UrbanAssessment {
    let mut observed_indicators = Vec::new();
    let mut unavailable_indicators = Vec::new();

    if obs.heat_index_c.is_some_and(f64::is_finite) {
        observed_indicators.push(UrbanIndicator::Heat);
    } else {
        unavailable_indicators.push(UrbanIndicator::Heat);
    }

    if obs.waterlogging_verified {
        observed_indicators.push(UrbanIndicator::Waterlogging);
    } else {
        unavailable_indicators.push(UrbanIndicator::Waterlogging);
    }

    if obs.aqi.is_some() {
        observed_indicators.push(UrbanIndicator::AirQuality);
    } else {
        unavailable_indicators.push(UrbanIndicator::AirQuality);
    }

    let stress = if observed_indicators.is_empty() {
        None
    } else {
        Some(stress(obs))
    };

    UrbanAssessment {
        stress,
        observed_indicators,
        unavailable_indicators,
    }
}

pub fn stress(obs: &UrbanObservation) -> UrbanStress {
    let mut score = 0;
    if obs.waterlogging_verified {
        score += 2;
    }
    if obs
        .heat_index_c
        .filter(|value| value.is_finite())
        .is_some_and(|h| h >= 40.0)
    {
        score += 2;
    } else if obs
        .heat_index_c
        .filter(|value| value.is_finite())
        .is_some_and(|h| h >= 35.0)
    {
        score += 1;
    }
    if obs.aqi.map(|a| a >= 200).unwrap_or(false) {
        score += 2;
    } else if obs.aqi.map(|a| a >= 100).unwrap_or(false) {
        score += 1;
    }
    match score {
        0 => UrbanStress::None,
        1 | 2 => UrbanStress::Moderate,
        _ => UrbanStress::High,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_stress() {
        let o = UrbanObservation {
            unit_id: 1,
            heat_index_c: Some(42.0),
            waterlogging_verified: true,
            aqi: Some(250),
            observed_at_unix: 0,
        };
        assert_eq!(stress(&o), UrbanStress::High);
    }
}
