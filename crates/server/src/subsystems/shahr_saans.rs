//! SHAHR-SAANS service: urban observations and stress.

use nirapad_domain::subsystems::shahr_saans::{
    assess, stress, UrbanAssessment, UrbanObservation, UrbanStress,
};
use std::sync::Mutex;

pub struct ShahrSaansService {
    obs: Mutex<Vec<UrbanObservation>>,
}

impl Default for ShahrSaansService {
    fn default() -> Self {
        Self {
            obs: Mutex::new(Vec::new()),
        }
    }
}

impl ShahrSaansService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&self, o: UrbanObservation) -> UrbanStress {
        let s = stress(&o);
        self.obs.lock().expect("lock").push(o);
        s
    }

    pub fn latest_for(&self, unit_id: i64) -> Option<(UrbanObservation, UrbanStress)> {
        self.obs
            .lock()
            .expect("lock")
            .iter()
            .rev()
            .find(|o| o.unit_id == unit_id)
            .map(|o| (o.clone(), stress(o)))
    }

    pub fn latest_assessment_for(
        &self,
        unit_id: i64,
    ) -> Option<(UrbanObservation, UrbanAssessment)> {
        self.obs
            .lock()
            .expect("lock")
            .iter()
            .rev()
            .find(|o| o.unit_id == unit_id)
            .map(|o| (o.clone(), assess(o)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records() {
        let s = ShahrSaansService::new();
        let st = s.record(UrbanObservation {
            unit_id: 1,
            heat_index_c: Some(42.0),
            waterlogging_verified: true,
            aqi: Some(250),
            observed_at_unix: 1,
        });
        assert_eq!(st, UrbanStress::High);
    }
}
