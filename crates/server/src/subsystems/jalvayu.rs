//! JALVAYU-ANUMAN service: climate projections with uncertainty.

use nirapad_domain::subsystems::jalvayu::{project, ClimateProjection};
use std::sync::Mutex;

pub struct JalvayuService {
    projections: Mutex<Vec<ClimateProjection>>,
}

impl Default for JalvayuService {
    fn default() -> Self {
        Self {
            projections: Mutex::new(Vec::new()),
        }
    }
}

impl JalvayuService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(
        &self,
        unit_id: i64,
        scenario: &str,
        horizon_year: i32,
        exposure: f64,
        uncertainty: f64,
    ) -> Option<ClimateProjection> {
        if !uncertainty.is_finite() {
            return None;
        }
        let p = project(unit_id, scenario, horizon_year, exposure, uncertainty)?;
        self.projections.lock().expect("lock").push(p.clone());
        Some(p)
    }

    pub fn for_unit(&self, unit_id: i64) -> Vec<ClimateProjection> {
        self.projections
            .lock()
            .expect("lock")
            .iter()
            .filter(|p| p.unit_id == unit_id)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_uncertainty_band() {
        let s = JalvayuService::new();
        assert!(s.add(1, "ssp245", 2050, 0.5, -1.0).is_none());
        assert!(s.add(1, "ssp245", 2050, 0.5, 0.1).is_some());
    }
}
