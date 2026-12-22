//! VARSHA-DRISHTI — rainfall / flood candidate inputs only (no live hazard write).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RainfallCandidate {
    pub unit_id: i64,
    pub mean_mm: f64,
    pub period_start_unix: i64,
    pub period_end_unix: i64,
    pub source: String,
    #[serde(default)]
    pub observed_cells: usize,
    #[serde(default)]
    pub missing_cells: usize,
    #[serde(default)]
    pub coverage_fraction: f64,
    /// Descriptive standard error across available masked cells, not sensor accuracy.
    #[serde(default)]
    pub spatial_standard_error_mm: Option<f64>,
}

impl RainfallCandidate {
    pub fn is_degraded(&self) -> bool {
        self.missing_cells > 0
    }
}

/// Aggregate grid cells over a unit mask (caller supplies cell values already masked).
pub fn mean_over_cells(cells: &[f64]) -> Option<f64> {
    let mut count = 0usize;
    let mut sum = 0.0;
    for value in cells.iter().copied().filter(|value| value.is_finite()) {
        count += 1;
        sum += value;
    }
    if count == 0 {
        return None;
    }
    let mean = sum / count as f64;
    mean.is_finite().then_some(mean)
}

/// Candidate only — does not transition hazard state.
pub fn to_candidate(
    unit_id: i64,
    cells: &[f64],
    start: i64,
    end: i64,
    source: &str,
) -> Option<RainfallCandidate> {
    if unit_id <= 0
        || start >= end
        || source.trim().is_empty()
        || cells
            .iter()
            .any(|value| value.is_finite() && *value < 0.0)
    {
        return None;
    }
    let mean_mm = mean_over_cells(cells)?;
    let observed_cells = cells.iter().filter(|value| value.is_finite()).count();
    let missing_cells = cells.len() - observed_cells;
    let spatial_standard_error_mm = if observed_cells > 1 {
        let squared_deviations: f64 = cells
            .iter()
            .copied()
            .filter(|value| value.is_finite())
            .map(|value| (value - mean_mm).powi(2))
            .sum();
        let standard_error =
            (squared_deviations / (observed_cells * (observed_cells - 1)) as f64).sqrt();
        standard_error.is_finite().then_some(standard_error)
    } else {
        None
    };
    Some(RainfallCandidate {
        unit_id,
        mean_mm,
        period_start_unix: start,
        period_end_unix: end,
        source: source.into(),
        observed_cells,
        missing_cells,
        coverage_fraction: observed_cells as f64 / cells.len() as f64,
        spatial_standard_error_mm,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mean() {
        assert!((mean_over_cells(&[1.0, 3.0, 5.0]).unwrap() - 3.0).abs() < 1e-9);
        assert!(mean_over_cells(&[]).is_none());
    }
}
