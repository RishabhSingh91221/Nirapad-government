//! Quality gate before publication (GUNAVATTA, spec section 6.4 and the subsystem contract).
//! Findings are recorded and never corrected: a value is never filled, interpolated or changed.
//! A blocked publication needs a second person's recorded exception. Everything here is pure;
//! the caller supplies the rows, the previous version and the current day.

use std::collections::{HashMap, HashSet};

use nirapad_domain::ingest::{ColumnKind, ColumnSpec};
use nirapad_domain::subsystems::gunavatta::{
    build_report, sudden_jump, QualityFinding, QualityFindingKind, QualityReport, QualityThresholds,
};
use serde_json::Value;

/// Largest relative change between one unit's readings before the change is flagged.
const MAX_RELATIVE_JUMP: f64 = 0.5;

pub struct GateOutcome {
    pub report: QualityReport,
    pub blocked: bool,
}

/// Days since 1970-01-01 for a `YYYY-MM-DD` date. Rejects impossible dates such as 2026-02-30.
pub fn parse_day(s: &str) -> Option<i64> {
    let mut parts = s.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let days = days_from_civil(y, m, d);
    // Round-trip check: a day that does not exist maps to a different calendar date.
    (civil_from_days(days) == (y, m, d)).then_some(days)
}

/// Howard Hinnant's day-count algorithm (proleptic Gregorian calendar).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn text_of<'a>(payload: &'a Value, field: &str) -> Option<&'a str> {
    payload
        .get(field)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn number_of(payload: &Value, field: &str) -> Option<f64> {
    text_of(payload, field)?.parse::<f64>().ok()
}

fn finding(
    kind: QualityFindingKind,
    field: &str,
    row_hint: Option<i32>,
    message: &str,
) -> QualityFinding {
    QualityFinding {
        kind,
        field: field.to_string(),
        row_hint: row_hint.map(|r| r as usize),
        message: message.to_string(),
    }
}

/// Identity of a row for duplicate detection: every required value, joined.
fn key_of(specs: &[ColumnSpec], payload: &Value) -> String {
    specs
        .iter()
        .filter(|s| s.required)
        .map(|s| text_of(payload, s.name).unwrap_or("").to_string())
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

/// Findings for the accepted rows of one upload, compared with the latest published version.
pub fn findings(
    specs: &[ColumnSpec],
    rows: &[(i32, Value)],
    previous: &[(i32, Value)],
    today: i64,
    thresholds: &QualityThresholds,
) -> Vec<QualityFinding> {
    let mut out = Vec::new();

    // 1. Required values must be present and non-empty.
    for (row_no, payload) in rows {
        for spec in specs.iter().filter(|s| s.required) {
            if text_of(payload, spec.name).is_none() {
                out.push(finding(
                    QualityFindingKind::MissingRequired,
                    spec.name,
                    Some(*row_no),
                    "required value missing",
                ));
            }
        }
    }

    // 2. Duplicate rate: rows that repeat every required value.
    if !rows.is_empty() {
        let keys: Vec<String> = rows.iter().map(|(_, p)| key_of(specs, p)).collect();
        let unique: HashSet<&String> = keys.iter().collect();
        let rate = (keys.len() - unique.len()) as f64 / keys.len() as f64;
        if rate > thresholds.max_duplicate_rate {
            out.push(finding(
                QualityFindingKind::DuplicateRate,
                "all",
                None,
                "duplicate rows above the declared rate",
            ));
        }
    }

    // 3. Freshness: the newest observation date must fall inside the declared window.
    if let Some(date_field) = specs
        .iter()
        .find(|s| matches!(s.kind, ColumnKind::Date))
        .map(|s| s.name)
    {
        let newest = rows
            .iter()
            .filter_map(|(_, p)| text_of(p, date_field).and_then(parse_day))
            .max();
        let window_days = thresholds.max_stale_hours / 24;
        match newest {
            Some(day) if today - day > window_days => out.push(finding(
                QualityFindingKind::StaleSource,
                date_field,
                None,
                "newest observation is older than the declared window",
            )),
            None if !rows.is_empty() => out.push(finding(
                QualityFindingKind::StaleSource,
                date_field,
                None,
                "no readable observation date",
            )),
            _ => {}
        }
    }

    // 4. Sudden jumps against the previous version, per unit. Flagged, never corrected.
    if let Some(level_field) = specs
        .iter()
        .find(|s| matches!(s.kind, ColumnKind::Number { .. }))
        .map(|s| s.name)
    {
        let before: HashMap<String, f64> = previous
            .iter()
            .filter_map(|(_, p)| {
                Some((
                    text_of(p, "unit_code")?.to_string(),
                    number_of(p, level_field)?,
                ))
            })
            .collect();
        for (row_no, payload) in rows {
            let (Some(unit), Some(now)) = (
                text_of(payload, "unit_code"),
                number_of(payload, level_field),
            ) else {
                continue;
            };
            if let Some(prev) = before.get(unit) {
                if sudden_jump(*prev, now, MAX_RELATIVE_JUMP) {
                    out.push(finding(
                        QualityFindingKind::SuddenJump,
                        level_field,
                        Some(*row_no),
                        "change from the previous version exceeds the declared limit",
                    ));
                }
            }
        }
    }
    out
}

/// Builds the report for one upload and says whether it blocks publication.
pub fn gate(
    upload_id: i64,
    findings: Vec<QualityFinding>,
    exception_recorded: bool,
) -> GateOutcome {
    let report = build_report(
        upload_id,
        findings,
        &QualityThresholds::default(),
        exception_recorded,
    );
    GateOutcome {
        blocked: report.blocks_publish,
        report,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::schema::water_level_readings;
    use serde_json::json;

    fn row(unit: &str, date: &str, level: &str) -> Value {
        json!({ "unit_code": unit, "observed_on": date, "level_m": level })
    }

    fn kinds(findings: &[QualityFinding]) -> Vec<QualityFindingKind> {
        findings.iter().map(|f| f.kind).collect()
    }

    #[test]
    fn dates_are_parsed_and_impossible_dates_refused() {
        assert_eq!(parse_day("1970-01-01"), Some(0));
        assert_eq!(
            parse_day("2026-12-20").map(civil_from_days),
            Some((2026, 12, 20))
        );
        assert_eq!(parse_day("2026-02-30"), None);
        assert_eq!(parse_day("2026-13-01"), None);
        assert_eq!(parse_day("20-12-2026"), None);
        assert_eq!(parse_day("2026-12-20-01"), None);
    }

    #[test]
    fn leap_days_follow_the_calendar() {
        assert!(parse_day("2028-02-29").is_some());
        assert!(parse_day("2026-02-29").is_none());
        assert!(parse_day("2000-02-29").is_some());
        assert!(parse_day("1900-02-29").is_none());
    }

    #[test]
    fn clean_rows_produce_no_findings() {
        let specs = water_level_readings();
        let rows = vec![
            (1, row("A", "2026-12-20", "1.5")),
            (2, row("B", "2026-12-20", "0.7")),
        ];
        let today = parse_day("2026-12-21").unwrap();
        let f = findings(&specs, &rows, &[], today, &QualityThresholds::default());
        assert!(f.is_empty(), "unexpected findings: {f:?}");
    }

    #[test]
    fn missing_required_value_is_found_with_its_row() {
        let specs = water_level_readings();
        let rows = vec![(7, json!({ "unit_code": "A", "observed_on": "2026-12-20" }))];
        let today = parse_day("2026-12-21").unwrap();
        let f = findings(&specs, &rows, &[], today, &QualityThresholds::default());
        assert_eq!(kinds(&f), vec![QualityFindingKind::MissingRequired]);
        assert_eq!(f[0].row_hint, Some(7));
        assert_eq!(f[0].field, "level_m");
    }

    #[test]
    fn stale_newest_observation_is_flagged() {
        let specs = water_level_readings();
        let rows = vec![(1, row("A", "2026-12-01", "1.5"))];
        let today = parse_day("2026-12-21").unwrap();
        let f = findings(&specs, &rows, &[], today, &QualityThresholds::default());
        assert!(kinds(&f).contains(&QualityFindingKind::StaleSource));
    }

    #[test]
    fn sudden_jump_against_previous_version_is_flagged_not_corrected() {
        let specs = water_level_readings();
        let previous = vec![(1, row("A", "2026-12-19", "1.0"))];
        let rows = vec![(1, row("A", "2026-12-20", "3.0"))];
        let today = parse_day("2026-12-21").unwrap();
        let f = findings(
            &specs,
            &rows,
            &previous,
            today,
            &QualityThresholds::default(),
        );
        assert_eq!(kinds(&f), vec![QualityFindingKind::SuddenJump]);
    }

    #[test]
    fn repeated_rows_above_the_declared_rate_are_flagged() {
        let specs = water_level_readings();
        let same = row("A", "2026-12-20", "1.5");
        let rows: Vec<(i32, Value)> = (1..=4).map(|n| (n, same.clone())).collect();
        let today = parse_day("2026-12-21").unwrap();
        let f = findings(&specs, &rows, &[], today, &QualityThresholds::default());
        assert!(kinds(&f).contains(&QualityFindingKind::DuplicateRate));
    }

    #[test]
    fn gate_blocks_below_threshold_and_an_exception_lets_it_through() {
        let three: Vec<QualityFinding> = (0..3)
            .map(|_| finding(QualityFindingKind::SuddenJump, "level_m", None, "x"))
            .collect();
        assert!(gate(1, three.clone(), false).blocked);
        assert!(!gate(1, three, true).blocked);
        assert!(!gate(1, Vec::new(), false).blocked);
    }
}
