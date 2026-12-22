//! BHUMI-NETRA service: land cover snapshots and change.

use nirapad_domain::subsystems::bhumi_netra::{change, LandCoverChange, LandCoverSnapshot};
use std::collections::HashMap;
use std::sync::Mutex;

pub struct BhumiNetraService {
    snaps: Mutex<HashMap<(i64, i32), LandCoverSnapshot>>,
}

impl Default for BhumiNetraService {
    fn default() -> Self {
        Self {
            snaps: Mutex::new(HashMap::new()),
        }
    }
}

impl BhumiNetraService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn put(&self, snap: LandCoverSnapshot) {
        self.snaps
            .lock()
            .expect("lock")
            .insert((snap.unit_id, snap.year), snap);
    }

    pub fn change(&self, unit_id: i64, from_year: i32, to_year: i32) -> Option<LandCoverChange> {
        let map = self.snaps.lock().expect("lock");
        let a = map.get(&(unit_id, from_year))?;
        let b = map.get(&(unit_id, to_year))?;
        change(a, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_ok() {
        let s = BhumiNetraService::new();
        s.put(LandCoverSnapshot {
            unit_id: 1,
            year: 2015,
            shares: vec![("crop".into(), 0.5)],
        });
        s.put(LandCoverSnapshot {
            unit_id: 1,
            year: 2020,
            shares: vec![("crop".into(), 0.4)],
        });
        let c = s.change(1, 2015, 2020).unwrap();
        assert!((c.deltas[0].1 - (-0.1)).abs() < 1e-9);
    }
}
