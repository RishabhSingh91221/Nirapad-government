//! GRAM-SUCHNA service: profiles with small-cell suppression.

use nirapad_domain::subsystems::gram_suchna::{apply_small_cell, UnitProfile};
use std::collections::HashMap;
use std::sync::Mutex;

pub struct GramSuchnaService {
    profiles: Mutex<HashMap<i64, UnitProfile>>,
    min_pop: u32,
}

impl GramSuchnaService {
    pub fn new(min_pop: u32) -> Self {
        Self {
            profiles: Mutex::new(HashMap::new()),
            min_pop,
        }
    }

    pub fn upsert(&self, profile: UnitProfile) {
        self.profiles
            .lock()
            .expect("lock")
            .insert(profile.unit_id, profile);
    }

    pub fn get_published(&self, unit_id: i64) -> Option<UnitProfile> {
        self.profiles
            .lock()
            .expect("lock")
            .get(&unit_id)
            .map(|p| apply_small_cell(p, self.min_pop))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppresses() {
        let s = GramSuchnaService::new(10);
        s.upsert(UnitProfile {
            unit_id: 1,
            population: 3,
            indicators: vec![("rate".into(), 0.5)],
        });
        let p = s.get_published(1).unwrap();
        assert!(p.indicators[0].1.is_nan());
    }
}
