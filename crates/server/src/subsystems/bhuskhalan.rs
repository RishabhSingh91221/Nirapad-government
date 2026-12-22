//! BHUSKHALAN-NIGRANI service.

use nirapad_domain::subsystems::bhuskhalan::{
    assess, assess_intensity_duration, LandslideAssessment, RainfallIntensityDurationAssessment,
    Susceptibility,
};
use std::collections::HashMap;
use std::sync::Mutex;

pub struct BhuskhalanService {
    static_map: Mutex<HashMap<i64, Susceptibility>>,
    assessments: Mutex<Vec<LandslideAssessment>>,
    intensity_duration_assessments: Mutex<Vec<RainfallIntensityDurationAssessment>>,
}

impl Default for BhuskhalanService {
    fn default() -> Self {
        Self {
            static_map: Mutex::new(HashMap::new()),
            assessments: Mutex::new(Vec::new()),
            intensity_duration_assessments: Mutex::new(Vec::new()),
        }
    }
}

impl BhuskhalanService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_static(&self, unit_id: i64, class: Susceptibility) {
        self.static_map.lock().expect("lock").insert(unit_id, class);
    }

    pub fn evaluate(
        &self,
        unit_id: i64,
        rainfall_mm_24h: f64,
        trigger_threshold_mm: f64,
    ) -> Option<LandslideAssessment> {
        let class = *self.static_map.lock().expect("lock").get(&unit_id)?;
        let a = assess(unit_id, class, rainfall_mm_24h, trigger_threshold_mm);
        self.assessments.lock().expect("lock").push(a.clone());
        Some(a)
    }

    pub fn evaluate_intensity_duration(
        &self,
        unit_id: i64,
        rainfall_mm: f64,
        duration_hours: f64,
        trigger_threshold_mm_per_hour: f64,
    ) -> Option<RainfallIntensityDurationAssessment> {
        let class = *self.static_map.lock().expect("lock").get(&unit_id)?;
        let assessment = assess_intensity_duration(
            unit_id,
            class,
            rainfall_mm,
            duration_hours,
            trigger_threshold_mm_per_hour,
        )?;
        self.intensity_duration_assessments
            .lock()
            .expect("lock")
            .push(assessment.clone());
        Some(assessment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluate_high() {
        let s = BhuskhalanService::new();
        s.set_static(1, Susceptibility::VeryHigh);
        let a = s.evaluate(1, 100.0, 50.0).unwrap();
        assert!(a.rainfall_triggered);
    }
}
