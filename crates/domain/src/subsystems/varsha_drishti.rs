//! VARSHA-DRISHTI — rainfall / flood candidate inputs only (no live hazard write).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RainfallCandidate {
    pub unit_id: i64,
    pub mean_mm: f64,
    pub period_start_unix: i64,
    pub period_end_unix: i64,
    pub source: String,
}

/// Aggregate grid cells over a unit mask (caller supplies cell values already masked).
pub fn mean_over_cells(cells: &[f64]) -> Option<f64> {
    if cells.is_empty() {
        return None;
    }
    let sum: f64 = cells.iter().sum();
    Some(sum / cells.len() as f64)
}

/// Candidate only — does not transition hazard state.
pub fn to_candidate(
    unit_id: i64,
    cells: &[f64],
    start: i64,
    end: i64,
    source: &str,
) -> Option<RainfallCandidate> {
    mean_over_cells(cells).map(|mean_mm| RainfallCandidate {
        unit_id,
        mean_mm,
        period_start_unix: start,
        period_end_unix: end,
        source: source.into(),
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
