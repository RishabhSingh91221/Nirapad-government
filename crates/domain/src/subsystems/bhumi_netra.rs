//! BHUMI-NETRA — land cover change between dated classifications.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandCoverSnapshot {
    pub unit_id: i64,
    pub year: i32,
    /// Class label -> area share 0..1
    pub shares: Vec<(String, f64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandCoverChange {
    pub unit_id: i64,
    pub from_year: i32,
    pub to_year: i32,
    pub deltas: Vec<(String, f64)>,
}

pub fn change(a: &LandCoverSnapshot, b: &LandCoverSnapshot) -> Option<LandCoverChange> {
    if a.unit_id != b.unit_id {
        return None;
    }
    let mut deltas = Vec::new();
    for (label, share_b) in &b.shares {
        let share_a = a
            .shares
            .iter()
            .find(|(l, _)| l == label)
            .map(|(_, s)| *s)
            .unwrap_or(0.0);
        deltas.push((label.clone(), share_b - share_a));
    }
    Some(LandCoverChange {
        unit_id: a.unit_id,
        from_year: a.year,
        to_year: b.year,
        deltas,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta() {
        let a = LandCoverSnapshot {
            unit_id: 1,
            year: 2015,
            shares: vec![("crop".into(), 0.5), ("forest".into(), 0.3)],
        };
        let b = LandCoverSnapshot {
            unit_id: 1,
            year: 2020,
            shares: vec![("crop".into(), 0.4), ("forest".into(), 0.35)],
        };
        let c = change(&a, &b).unwrap();
        assert!((c.deltas[0].1 - (-0.1)).abs() < 1e-9);
    }
}
