//! JSON-lines ingest (spec 6.1, G3): one JSON object per line. Each line is checked when it is
//! staged: it must be a JSON object, it must not nest objects or arrays, and it must carry every
//! required column of the dataset. A failing line is rejected with its reasons and kept for review.
//! Values are staged as text, as every other staged payload is, so numbers and booleans become
//! their text form.

use serde_json::{Map, Value};

use nirapad_domain::ingest::ColumnSpec;

use super::store::RejectedRow;

/// Largest number of lines accepted in one file.
pub const MAX_LINES: usize = 100_000;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum JsonlError {
    #[error("no lines")]
    Empty,
    #[error("too many lines")]
    TooMany,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedLines {
    /// Accepted lines as (line number, staged payload). Numbers start at 1.
    pub accepted: Vec<(i32, Value)>,
    pub rejected: Vec<RejectedRow>,
}

/// True when the content is several JSON values, one per line, rather than one JSON document.
pub fn looks_like_jsonl(data: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(data) else {
        return false;
    };
    if serde_json::from_str::<Value>(text).is_ok() {
        return false;
    }
    text.lines()
        .find(|l| !l.trim().is_empty())
        .and_then(|first| serde_json::from_str::<Value>(first).ok())
        .is_some_and(|v| v.is_object())
}

pub fn parse_lines(text: &str, specs: &[ColumnSpec]) -> Result<ParsedLines, JsonlError> {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .collect();
    if lines.is_empty() {
        return Err(JsonlError::Empty);
    }
    if lines.len() > MAX_LINES {
        return Err(JsonlError::TooMany);
    }
    let mut accepted = Vec::new();
    let mut rejected = Vec::new();
    for (idx, line) in lines {
        let row_no = (idx + 1) as i32;
        match check_line(line, specs) {
            Ok(payload) => accepted.push((row_no, payload)),
            Err((reasons, payload)) => rejected.push(RejectedRow {
                row_no,
                payload,
                reasons,
            }),
        }
    }
    Ok(ParsedLines { accepted, rejected })
}

/// Checks one line. On failure returns the reasons and the raw line as text, so a reviewer sees
/// exactly what was refused.
fn check_line(line: &str, specs: &[ColumnSpec]) -> Result<Value, (Vec<String>, Value)> {
    let raw = Value::String(line.to_string());
    let value: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => return Err((vec!["line:NotJson".to_string()], raw)),
    };
    let Value::Object(map) = value else {
        return Err((vec!["line:NotObject".to_string()], raw));
    };
    let mut reasons = Vec::new();
    let mut staged = Map::new();
    for (key, v) in &map {
        match v {
            Value::String(s) => {
                staged.insert(key.clone(), Value::String(s.clone()));
            }
            Value::Number(_) | Value::Bool(_) => {
                staged.insert(key.clone(), Value::String(v.to_string()));
            }
            Value::Null => {
                staged.insert(key.clone(), Value::String(String::new()));
            }
            Value::Array(_) | Value::Object(_) => {
                reasons.push(format!("{key}:Nested"));
            }
        }
    }
    for spec in specs.iter().filter(|s| s.required) {
        let present = staged
            .get(spec.name)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if !present {
            reasons.push(format!("{}:MissingRequired", spec.name));
        }
    }
    if reasons.is_empty() {
        Ok(Value::Object(staged))
    } else {
        Err((reasons, raw))
    }
}

#[cfg(test)]
mod tests {
    use super::super::schema::water_level_readings;
    use super::*;

    #[test]
    fn content_is_recognised_as_lines_not_a_document() {
        assert!(looks_like_jsonl(b"{\"a\":1}\n{\"a\":2}\n"));
        assert!(!looks_like_jsonl(b"{\"a\":1}"));
        assert!(!looks_like_jsonl(b"unit_code,level_m\n"));
    }

    #[test]
    fn valid_lines_are_staged_as_text() {
        let text = "{\"unit_code\":\"D1\",\"observed_on\":\"2026-12-20\",\"level_m\":1.5}\n";
        let parsed = parse_lines(text, &water_level_readings()).unwrap();
        assert_eq!(parsed.accepted.len(), 1);
        assert_eq!(parsed.accepted[0].1["level_m"], "1.5");
        assert!(parsed.rejected.is_empty());
    }

    #[test]
    fn missing_required_column_is_rejected_with_its_reason() {
        let text = "{\"unit_code\":\"D1\"}\n";
        let parsed = parse_lines(text, &water_level_readings()).unwrap();
        assert!(parsed.accepted.is_empty());
        assert!(parsed.rejected[0]
            .reasons
            .contains(&"observed_on:MissingRequired".to_string()));
    }

    #[test]
    fn non_objects_and_nesting_are_rejected() {
        let text = "[1,2]\n{\"unit_code\":\"D1\",\"observed_on\":\"2026-12-20\",\"level_m\":1,\"x\":{}}\nnot json\n";
        let parsed = parse_lines(text, &water_level_readings()).unwrap();
        assert_eq!(parsed.rejected.len(), 3);
        assert!(parsed.rejected[0]
            .reasons
            .contains(&"line:NotObject".to_string()));
        assert!(parsed.rejected[1].reasons.contains(&"x:Nested".to_string()));
        assert!(parsed.rejected[2]
            .reasons
            .contains(&"line:NotJson".to_string()));
    }

    #[test]
    fn empty_input_is_refused() {
        assert_eq!(
            parse_lines("\n  \n", &water_level_readings()),
            Err(JsonlError::Empty)
        );
    }

    #[test]
    fn row_numbers_follow_the_file_lines() {
        let text = "\n{\"unit_code\":\"D1\",\"observed_on\":\"2026-12-20\",\"level_m\":1}\n";
        let parsed = parse_lines(text, &water_level_readings()).unwrap();
        assert_eq!(parsed.accepted[0].0, 2);
    }
}
