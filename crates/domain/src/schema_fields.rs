//! Typed fields and versioned dataset schemas (spec 6.5, G2). Pure validation of raw text values.
//! Every field type the spec lists is here: text, numbers with bounds, booleans, enumerations,
//! dates, periods, geographic references, relationships, evidence references and calculated fields.
//! Calculated fields are never accepted as input. Breaking changes between schema versions are
//! detected so that they can be refused without a migration plan.

use std::collections::HashSet;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq)]
pub enum FieldType {
    Text {
        max_len: usize,
    },
    Number {
        min: f64,
        max: f64,
    },
    Boolean,
    Enumeration {
        allowed: Vec<String>,
    },
    Date,
    /// Two dates `YYYY-MM-DD/YYYY-MM-DD`, start not after end.
    Period,
    /// Official geographic code of the given level.
    GeoRef {
        level: String,
    },
    /// Identifier of a record in another dataset.
    Relationship {
        target: String,
    },
    /// `sha256:` followed by 64 lowercase hex characters.
    Evidence,
    /// Derived from other fields. Never supplied by a user.
    Calculated,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDef {
    pub name: String,
    pub required: bool,
    pub ty: FieldType,
}

#[derive(Debug, Error, PartialEq)]
pub enum FieldError {
    #[error("{field} is required")]
    Required { field: String },
    #[error("{field} is too long")]
    TooLong { field: String },
    #[error("{field} is not a number within its bounds")]
    NumberOutOfRange { field: String },
    #[error("{field} must be true or false")]
    NotBoolean { field: String },
    #[error("{field} is not one of the allowed values")]
    NotAllowed { field: String },
    #[error("{field} is not a valid date")]
    NotDate { field: String },
    #[error("{field} is not a valid period")]
    NotPeriod { field: String },
    #[error("{field} is not a positive code")]
    NotCode { field: String },
    #[error("{field} is not an evidence reference")]
    NotEvidence { field: String },
    #[error("{field} is calculated and cannot be supplied")]
    Calculated { field: String },
}

/// Validates one raw value against one field. An empty value is valid only when optional.
pub fn validate_value(field: &FieldDef, raw: &str) -> Result<(), FieldError> {
    let name = field.name.clone();
    let value = raw.trim();
    if value.is_empty() {
        return if field.required {
            Err(FieldError::Required { field: name })
        } else {
            Ok(())
        };
    }
    match &field.ty {
        FieldType::Text { max_len } => {
            if value.chars().count() > *max_len {
                Err(FieldError::TooLong { field: name })
            } else {
                Ok(())
            }
        }
        FieldType::Number { min, max } => match value.parse::<f64>() {
            Ok(n) if n.is_finite() && n >= *min && n <= *max => Ok(()),
            _ => Err(FieldError::NumberOutOfRange { field: name }),
        },
        FieldType::Boolean => match value {
            "true" | "false" => Ok(()),
            _ => Err(FieldError::NotBoolean { field: name }),
        },
        FieldType::Enumeration { allowed } => {
            if allowed.iter().any(|a| a == value) {
                Ok(())
            } else {
                Err(FieldError::NotAllowed { field: name })
            }
        }
        FieldType::Date => parse_date(value)
            .map(|_| ())
            .ok_or(FieldError::NotDate { field: name }),
        FieldType::Period => {
            let (start, end) = value.split_once('/').ok_or_else(|| FieldError::NotPeriod {
                field: name.clone(),
            })?;
            match (parse_date(start), parse_date(end)) {
                (Some(s), Some(e)) if s <= e => Ok(()),
                _ => Err(FieldError::NotPeriod { field: name }),
            }
        }
        FieldType::GeoRef { .. } | FieldType::Relationship { .. } => match value.parse::<u64>() {
            Ok(n) if n > 0 => Ok(()),
            _ => Err(FieldError::NotCode { field: name }),
        },
        FieldType::Evidence => {
            let ok = value.strip_prefix("sha256:").is_some_and(|h| {
                h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            });
            if ok {
                Ok(())
            } else {
                Err(FieldError::NotEvidence { field: name })
            }
        }
        FieldType::Calculated => Err(FieldError::Calculated { field: name }),
    }
}

/// Days from 1970-01-01 for a valid `YYYY-MM-DD` date, otherwise `None`.
pub fn parse_date(s: &str) -> Option<i64> {
    let mut parts = s.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || s.len() != 10 || !(1..=12).contains(&m) || d < 1 {
        return None;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days_in_month = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if d > days_in_month {
        return None;
    }
    // Days from 1970-01-01 by summing whole years and months.
    let mut days: i64 = 0;
    if y >= 1970 {
        for year in 1970..y {
            days += if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                366
            } else {
                365
            };
        }
    } else {
        return None;
    }
    let month_lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    days += month_lengths[..(m as usize - 1)].iter().sum::<i64>();
    Some(days + d - 1)
}

/// A versioned dataset schema.
#[derive(Debug, Clone, PartialEq)]
pub struct DatasetSchema {
    pub dataset: String,
    pub version: u32,
    pub fields: Vec<FieldDef>,
}

/// Errors in a row, as (field, reason), or `Ok` when every value is valid. Unknown columns are
/// reported too, so a misspelt header cannot pass silently.
pub fn validate_row(schema: &DatasetSchema, row: &[(&str, &str)]) -> Result<(), Vec<FieldError>> {
    let known: HashSet<&str> = schema.fields.iter().map(|f| f.name.as_str()).collect();
    let mut errors = Vec::new();
    for field in &schema.fields {
        let value = row
            .iter()
            .find(|(k, _)| *k == field.name)
            .map(|(_, v)| *v)
            .unwrap_or("");
        if let Err(e) = validate_value(field, value) {
            errors.push(e);
        }
    }
    for (column, _) in row {
        if !known.contains(column) {
            errors.push(FieldError::NotAllowed {
                field: column.to_string(),
            });
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Changes between two schema versions that would reinterpret historical values. Each entry says
/// what broke. An empty list means the change is compatible.
pub fn breaking_changes(old: &DatasetSchema, new: &DatasetSchema) -> Vec<String> {
    let mut out = Vec::new();
    for field in &old.fields {
        match new.fields.iter().find(|f| f.name == field.name) {
            None => out.push(format!("field {} was removed", field.name)),
            Some(n) => {
                if n.ty != field.ty {
                    out.push(format!("field {} changed type", field.name));
                }
                if n.required && !field.required {
                    out.push(format!("field {} became required", field.name));
                }
            }
        }
    }
    for field in &new.fields {
        let existed = old.fields.iter().any(|f| f.name == field.name);
        if !existed && field.required {
            out.push(format!("new required field {}", field.name));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(name: &str, required: bool, ty: FieldType) -> FieldDef {
        FieldDef {
            name: name.into(),
            required,
            ty,
        }
    }

    #[test]
    fn dates_are_checked_against_the_calendar() {
        assert_eq!(parse_date("1970-01-01"), Some(0));
        assert!(parse_date("2028-02-29").is_some());
        assert!(parse_date("2026-02-29").is_none());
        assert!(parse_date("2026-4-1").is_none());
        assert!(parse_date("1969-12-31").is_none());
    }

    #[test]
    fn number_bounds_are_enforced() {
        let f = def(
            "level",
            true,
            FieldType::Number {
                min: 0.0,
                max: 50.0,
            },
        );
        assert!(validate_value(&f, "12.5").is_ok());
        assert!(validate_value(&f, "51").is_err());
        assert!(validate_value(&f, "NaN").is_err());
    }

    #[test]
    fn periods_must_be_ordered() {
        let f = def("period", true, FieldType::Period);
        assert!(validate_value(&f, "2026-06-01/2026-06-30").is_ok());
        assert!(validate_value(&f, "2026-06-30/2026-06-01").is_err());
    }

    #[test]
    fn evidence_must_be_a_full_sha256_reference() {
        let f = def("evidence", false, FieldType::Evidence);
        let good = format!("sha256:{}", "ab".repeat(32));
        assert!(validate_value(&f, &good).is_ok());
        assert!(validate_value(&f, "sha256:abc").is_err());
    }

    #[test]
    fn calculated_fields_are_never_supplied() {
        let f = def("score", false, FieldType::Calculated);
        assert!(matches!(
            validate_value(&f, "0.5"),
            Err(FieldError::Calculated { .. })
        ));
    }

    #[test]
    fn optional_empty_is_valid_and_required_empty_is_not() {
        assert!(validate_value(&def("note", false, FieldType::Text { max_len: 5 }), "").is_ok());
        assert!(validate_value(&def("name", true, FieldType::Text { max_len: 5 }), "  ").is_err());
    }

    #[test]
    fn unknown_columns_are_reported() {
        let schema = DatasetSchema {
            dataset: "x".into(),
            version: 1,
            fields: vec![def("unit_code", true, FieldType::Text { max_len: 16 })],
        };
        let errors = validate_row(&schema, &[("unit_code", "D1"), ("unit_cod", "D1")]).unwrap_err();
        assert!(errors
            .iter()
            .any(|e| matches!(e, FieldError::NotAllowed { field } if field == "unit_cod")));
    }

    #[test]
    fn breaking_changes_are_detected() {
        let v1 = DatasetSchema {
            dataset: "x".into(),
            version: 1,
            fields: vec![
                def("a", false, FieldType::Boolean),
                def("b", false, FieldType::Boolean),
            ],
        };
        let v2 = DatasetSchema {
            dataset: "x".into(),
            version: 2,
            fields: vec![
                def("a", false, FieldType::Date),
                def("c", true, FieldType::Boolean),
            ],
        };
        let changes = breaking_changes(&v1, &v2);
        assert!(changes.iter().any(|c| c.contains("a changed type")));
        assert!(changes.iter().any(|c| c.contains("b was removed")));
        assert!(changes.iter().any(|c| c.contains("new required field c")));
        assert!(breaking_changes(&v1, &v1).is_empty());
    }
}
