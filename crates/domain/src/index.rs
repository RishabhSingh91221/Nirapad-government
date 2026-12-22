//! Composite index: six components, minimum coverage of 4, declared weights,
//! no silent renormalisation, inversion flags for hazard components.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Component {
    ServiceAccess,
    HazardExposure,
    EnvironmentalQuality,
    AgriculturalStability,
    UrbanEnvironment,
    ClimateVulnerability,
}

impl Component {
    pub const ALL: [Self; 6] = [
        Self::ServiceAccess,
        Self::HazardExposure,
        Self::EnvironmentalQuality,
        Self::AgriculturalStability,
        Self::UrbanEnvironment,
        Self::ClimateVulnerability,
    ];

    /// Higher raw value means worse outcome for these components.
    pub fn is_inverted(self) -> bool {
        matches!(self, Self::HazardExposure | Self::ClimateVulnerability)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeightSet {
    pub version: i64,
    pub weights: [(Component, f64); 6],
}

impl WeightSet {
    pub fn validate(&self) -> Result<(), IndexError> {
        let mut sum = 0.0;
        for (c, w) in &self.weights {
            if *w < 0.0 {
                return Err(IndexError::NegativeWeight(*c));
            }
            sum += w;
        }
        if (sum - 1.0).abs() > 1e-9 {
            return Err(IndexError::WeightsDoNotSumToOne { sum });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexInput {
    pub component: Component,
    /// Normalised score in [0.0, 1.0]. None means missing / no coverage.
    pub score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexResult {
    pub score: f64,
    pub coverage: usize,
    pub inverted_applied: Vec<Component>,
}

#[derive(Debug, Error, PartialEq)]
pub enum IndexError {
    #[error("weight for {0:?} is negative")]
    NegativeWeight(Component),
    #[error("weights sum to {sum}, must be 1.0")]
    WeightsDoNotSumToOne { sum: f64 },
    #[error("coverage {coverage} < 4; index not computed")]
    InsufficientCoverage { coverage: usize },
    #[error("score for {0:?} out of [0,1]")]
    ScoreOutOfRange(Component),
}

/// Compute composite index. Requires coverage >= 4 of 6.
/// Missing components are excluded; weights are **not** renormalised.
/// Inverted components flip the contribution (1.0 - score).
pub fn compute_index(
    weights: &WeightSet,
    inputs: &[IndexInput],
) -> Result<IndexResult, IndexError> {
    weights.validate()?;

    let mut coverage = 0usize;
    let mut weighted_sum = 0.0;
    let mut present_weight = 0.0;
    let mut inverted_applied = Vec::new();

    for (comp, w) in &weights.weights {
        let score = inputs
            .iter()
            .find(|i| i.component == *comp)
            .and_then(|i| i.score);

        match score {
            Some(s) if !(0.0..=1.0).contains(&s) => {
                return Err(IndexError::ScoreOutOfRange(*comp));
            }
            Some(s) => {
                coverage += 1;
                let contrib = if comp.is_inverted() {
                    inverted_applied.push(*comp);
                    1.0 - s
                } else {
                    s
                };
                weighted_sum += w * contrib;
                present_weight += w;
            }
            None => {}
        }
    }

    if coverage < 4 {
        return Err(IndexError::InsufficientCoverage { coverage });
    }

    // No renormalisation: score is weighted sum of present components only.
    // present_weight is kept for transparency but does not scale the result.
    let _ = present_weight;
    Ok(IndexResult {
        score: weighted_sum,
        coverage,
        inverted_applied,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn equal_weights() -> WeightSet {
        WeightSet {
            version: 1,
            weights: [
                (Component::ServiceAccess, 1.0 / 6.0),
                (Component::HazardExposure, 1.0 / 6.0),
                (Component::EnvironmentalQuality, 1.0 / 6.0),
                (Component::AgriculturalStability, 1.0 / 6.0),
                (Component::UrbanEnvironment, 1.0 / 6.0),
                (Component::ClimateVulnerability, 1.0 / 6.0),
            ],
        }
    }

    #[test]
    fn coverage_below_4_refused() {
        let w = equal_weights();
        let inputs = vec![
            IndexInput {
                component: Component::ServiceAccess,
                score: Some(0.8),
            },
            IndexInput {
                component: Component::HazardExposure,
                score: Some(0.2),
            },
            IndexInput {
                component: Component::EnvironmentalQuality,
                score: Some(0.7),
            },
        ];
        assert!(matches!(
            compute_index(&w, &inputs),
            Err(IndexError::InsufficientCoverage { coverage: 3 })
        ));
    }

    #[test]
    fn inversion_applied() {
        let w = equal_weights();
        let inputs: Vec<_> = Component::ALL
            .iter()
            .map(|c| IndexInput {
                component: *c,
                score: Some(0.0),
            })
            .collect();
        let r = compute_index(&w, &inputs).unwrap();
        // Inverted components with score 0 contribute 1.0 each
        assert!(r.inverted_applied.contains(&Component::HazardExposure));
        assert!(r
            .inverted_applied
            .contains(&Component::ClimateVulnerability));
        assert!((r.score - (2.0 / 6.0)).abs() < 1e-9);
    }

    #[test]
    fn negative_weight_refused() {
        let mut w = equal_weights();
        w.weights[0].1 = -0.1;
        assert!(matches!(w.validate(), Err(IndexError::NegativeWeight(_))));
    }

    #[test]
    fn no_renormalisation() {
        // Only 4 components present; missing ones simply contribute nothing.
        let w = equal_weights();
        let inputs = vec![
            IndexInput {
                component: Component::ServiceAccess,
                score: Some(1.0),
            },
            IndexInput {
                component: Component::HazardExposure,
                score: Some(0.0),
            },
            IndexInput {
                component: Component::EnvironmentalQuality,
                score: Some(1.0),
            },
            IndexInput {
                component: Component::AgriculturalStability,
                score: Some(1.0),
            },
        ];
        let r = compute_index(&w, &inputs).unwrap();
        assert_eq!(r.coverage, 4);
        // 1/6 * 1 + 1/6 * (1-0) + 1/6 * 1 + 1/6 * 1 = 4/6
        assert!((r.score - 4.0 / 6.0).abs() < 1e-9);
    }
}
