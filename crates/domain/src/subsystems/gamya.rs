//! GAMYA — service access, facility capacity, service gaps.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Facility {
    pub id: i64,
    pub name: String,
    pub capacity: u32,
    /// Units this facility serves.
    pub serves_unit_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceGap {
    pub unit_id: i64,
    pub demand: u32,
    pub capacity: u32,
    pub gap: i32,
}

pub fn capacity_for_unit(facilities: &[Facility], unit_id: i64) -> u32 {
    facilities
        .iter()
        .filter(|f| f.serves_unit_ids.contains(&unit_id))
        .map(|f| f.capacity)
        .sum()
}

pub fn service_gap(unit_id: i64, demand: u32, facilities: &[Facility]) -> ServiceGap {
    let capacity = capacity_for_unit(facilities, unit_id);
    ServiceGap {
        unit_id,
        demand,
        capacity,
        gap: demand as i32 - capacity as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_unit_facility() {
        let f = Facility {
            id: 1,
            name: "PHC".into(),
            capacity: 100,
            serves_unit_ids: vec![10, 11],
        };
        assert_eq!(capacity_for_unit(std::slice::from_ref(&f), 10), 100);
        let g = service_gap(10, 120, &[f]);
        assert_eq!(g.gap, 20);
    }
}
