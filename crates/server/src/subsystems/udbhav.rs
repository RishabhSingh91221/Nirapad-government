//! UDBHAV orchestration: dataset kinds catalogue (feeds ingest).

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct DatasetKind {
    pub code: String,
    pub description: String,
    pub required_columns: Vec<&'static str>,
}

pub struct UdbhavService;

impl UdbhavService {
    pub fn kinds() -> Vec<DatasetKind> {
        vec![
            DatasetKind {
                code: "water_level".into(),
                description: "Gauge water level observations".into(),
                required_columns: vec!["unit_code", "level_m", "observed_on"],
            },
            DatasetKind {
                code: "rainfall".into(),
                description: "Rainfall / flood candidate inputs".into(),
                required_columns: vec!["unit_code", "level_m", "observed_on"],
            },
            DatasetKind {
                code: "facilities".into(),
                description: "Service facilities and capacity".into(),
                required_columns: vec!["facility_id", "name", "capacity", "unit_codes"],
            },
            DatasetKind {
                code: "land_cover".into(),
                description: "Land cover class shares by unit/year".into(),
                required_columns: vec!["unit_code", "year", "class", "share"],
            },
            DatasetKind {
                code: "urban_obs".into(),
                description: "Urban heat, waterlogging, AQI".into(),
                required_columns: vec!["unit_code", "observed_at", "heat_c", "aqi"],
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_nonempty() {
        assert!(UdbhavService::kinds().len() >= 5);
    }
}
