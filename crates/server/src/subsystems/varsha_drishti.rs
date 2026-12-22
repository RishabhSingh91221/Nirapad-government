//! VARSHA-DRISHTI service: rainfall candidates (no live hazard write).

use nirapad_domain::subsystems::varsha_drishti::{to_candidate, RainfallCandidate};
use std::sync::Mutex;

pub struct VarshaDrishtiService {
    candidates: Mutex<Vec<RainfallCandidate>>,
}

impl Default for VarshaDrishtiService {
    fn default() -> Self {
        Self {
            candidates: Mutex::new(Vec::new()),
        }
    }
}

impl VarshaDrishtiService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ingest_grid(
        &self,
        unit_id: i64,
        cells: &[f64],
        start: i64,
        end: i64,
        source: &str,
    ) -> Option<RainfallCandidate> {
        let c = to_candidate(unit_id, cells, start, end, source)?;
        self.candidates.lock().expect("lock").push(c.clone());
        Some(c)
    }

    pub fn list_for_unit(&self, unit_id: i64) -> Vec<RainfallCandidate> {
        self.candidates
            .lock()
            .expect("lock")
            .iter()
            .filter(|c| c.unit_id == unit_id)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ingest_and_list() {
        let s = VarshaDrishtiService::new();
        assert!(s.ingest_grid(1, &[1.0, 3.0], 0, 1, "gpm").is_some());
        assert_eq!(s.list_for_unit(1).len(), 1);
        assert!(s.ingest_grid(1, &[], 0, 1, "gpm").is_none());
    }
}
