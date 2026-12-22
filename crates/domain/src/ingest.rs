//! Row validation rules and reason codes for ingested data.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IngestReason {
    MissingRequired,
    NotANumber,
    OutOfRange,
    BadDate,
}

#[derive(Debug, Error, PartialEq)]
#[error("{reason:?}: {field}")]
pub struct RowError {
    pub field: String,
    pub reason: IngestReason,
}

#[derive(Debug, Clone)]
pub struct ColumnSpec {
    pub name: &'static str,
    pub required: bool,
    pub kind: ColumnKind,
}

#[derive(Debug, Clone)]
pub enum ColumnKind {
    Text,
    Number {
        min: f64,
        max: f64,
    },
    /// Calendar day as YYYY-MM-DD or days-since-epoch integer.
    Date,
}

/// Validate a single row (map of field -> string value as parsed from CSV).
pub fn validate_row(
    specs: &[ColumnSpec],
    row: &std::collections::HashMap<String, String>,
) -> Result<(), Vec<RowError>> {
    let mut errors = Vec::new();
    for spec in specs {
        let val = row.get(spec.name);
        match val {
            None => {
                if spec.required {
                    errors.push(RowError {
                        field: spec.name.to_string(),
                        reason: IngestReason::MissingRequired,
                    });
                }
            }
            Some(s) if s.trim().is_empty() => {
                if spec.required {
                    errors.push(RowError {
                        field: spec.name.to_string(),
                        reason: IngestReason::MissingRequired,
                    });
                }
            }
            Some(s) => match &spec.kind {
                ColumnKind::Text => {}
                ColumnKind::Number { min, max } => match s.trim().parse::<f64>() {
                    Err(_) => errors.push(RowError {
                        field: spec.name.to_string(),
                        reason: IngestReason::NotANumber,
                    }),
                    Ok(n) if n < *min || n > *max => errors.push(RowError {
                        field: spec.name.to_string(),
                        reason: IngestReason::OutOfRange,
                    }),
                    Ok(_) => {}
                },
                ColumnKind::Date => {
                    if !is_plausible_date(s.trim()) {
                        errors.push(RowError {
                            field: spec.name.to_string(),
                            reason: IngestReason::BadDate,
                        });
                    }
                }
            },
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn is_plausible_date(s: &str) -> bool {
    // Accept YYYY-MM-DD or integer days-since-epoch in a reasonable range.
    if let Ok(d) = s.parse::<i32>() {
        return (0..=100_000).contains(&d);
    }
    if s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' {
        let y = &s[0..4];
        let m = &s[5..7];
        let d = &s[8..10];
        if let (Ok(y), Ok(m), Ok(d)) = (y.parse::<u16>(), m.parse::<u8>(), d.parse::<u8>()) {
            return (1970..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn water_level_schema() -> Vec<ColumnSpec> {
        vec![
            ColumnSpec {
                name: "unit_code",
                required: true,
                kind: ColumnKind::Text,
            },
            ColumnSpec {
                name: "level_m",
                required: true,
                kind: ColumnKind::Number {
                    min: -10.0,
                    max: 50.0,
                },
            },
            ColumnSpec {
                name: "observed_on",
                required: true,
                kind: ColumnKind::Date,
            },
        ]
    }

    #[test]
    fn missing_required() {
        let row = HashMap::new();
        let errs = validate_row(&water_level_schema(), &row).unwrap_err();
        assert!(errs
            .iter()
            .any(|e| e.reason == IngestReason::MissingRequired));
    }

    #[test]
    fn not_a_number() {
        let mut row = HashMap::new();
        row.insert("unit_code".into(), "U1".into());
        row.insert("level_m".into(), "abc".into());
        row.insert("observed_on".into(), "2024-06-01".into());
        let errs = validate_row(&water_level_schema(), &row).unwrap_err();
        assert!(errs.iter().any(|e| e.reason == IngestReason::NotANumber));
    }

    #[test]
    fn out_of_range() {
        let mut row = HashMap::new();
        row.insert("unit_code".into(), "U1".into());
        row.insert("level_m".into(), "99.0".into());
        row.insert("observed_on".into(), "2024-06-01".into());
        let errs = validate_row(&water_level_schema(), &row).unwrap_err();
        assert!(errs.iter().any(|e| e.reason == IngestReason::OutOfRange));
    }

    #[test]
    fn bad_date() {
        let mut row = HashMap::new();
        row.insert("unit_code".into(), "U1".into());
        row.insert("level_m".into(), "1.2".into());
        row.insert("observed_on".into(), "not-a-date".into());
        let errs = validate_row(&water_level_schema(), &row).unwrap_err();
        assert!(errs.iter().any(|e| e.reason == IngestReason::BadDate));
    }

    #[test]
    fn valid_row() {
        let mut row = HashMap::new();
        row.insert("unit_code".into(), "U1".into());
        row.insert("level_m".into(), "1.25".into());
        row.insert("observed_on".into(), "2024-06-01".into());
        assert!(validate_row(&water_level_schema(), &row).is_ok());
    }
}
