//! Column schemas for dataset kinds the platform can ingest. One definition drives validation
//! of uploads, staging and reporting, so they cannot disagree.

use nirapad_domain::ingest::{ColumnKind, ColumnSpec};

/// Schema for a dataset code, or None when the platform does not ingest that dataset.
pub fn spec_for(dataset_code: &str) -> Option<Vec<ColumnSpec>> {
    match dataset_code {
        "water_level_readings" => Some(water_level_readings()),
        "geo_boundaries" => Some(geo_boundaries()),
        _ => None,
    }
}

/// Boundary features: one row per feature, with its geometry as compact GeoJSON text.
pub fn geo_boundaries() -> Vec<ColumnSpec> {
    vec![
        ColumnSpec {
            name: "unit_code",
            required: true,
            kind: ColumnKind::Text,
        },
        ColumnSpec {
            name: "geometry_type",
            required: true,
            kind: ColumnKind::Text,
        },
        ColumnSpec {
            name: "geometry",
            required: true,
            kind: ColumnKind::Text,
        },
    ]
}

pub fn water_level_readings() -> Vec<ColumnSpec> {
    vec![
        ColumnSpec {
            name: "unit_code",
            required: true,
            kind: ColumnKind::Text,
        },
        ColumnSpec {
            name: "observed_on",
            required: true,
            kind: ColumnKind::Date,
        },
        ColumnSpec {
            name: "level_m",
            required: true,
            kind: ColumnKind::Number {
                min: 0.0,
                max: 200.0,
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_level_is_known_and_others_are_not() {
        assert_eq!(spec_for("water_level_readings").map(|s| s.len()), Some(3));
        assert!(spec_for("unknown").is_none());
    }
}
