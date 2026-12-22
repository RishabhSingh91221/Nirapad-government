//! GAMYA service: facilities and service gaps.

use nirapad_domain::subsystems::gamya::{service_gap, Facility, ServiceGap};
use std::sync::Mutex;

pub struct GamyaService {
    facilities: Mutex<Vec<Facility>>,
}

impl Default for GamyaService {
    fn default() -> Self {
        Self {
            facilities: Mutex::new(Vec::new()),
        }
    }
}

impl GamyaService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_facility(&self, f: Facility) {
        self.facilities.lock().expect("lock").push(f);
    }

    pub fn gap(&self, unit_id: i64, demand: u32) -> ServiceGap {
        let fac = self.facilities.lock().expect("lock");
        service_gap(unit_id, demand, &fac)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_positive() {
        let s = GamyaService::new();
        s.add_facility(Facility {
            id: 1,
            name: "PHC".into(),
            capacity: 50,
            serves_unit_ids: vec![10],
        });
        assert_eq!(s.gap(10, 80).gap, 30);
    }
}
