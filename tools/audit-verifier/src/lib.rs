//! Audit chain verifier library (spec 11.2). The CLI in main.rs is a thin wrapper; the logic lives
//! here so a server test can run the same verification on a real exported chain and read the
//! exit code, without spawning a process.
//!
//! Exit codes: 0 verified, 1 the chain or an anchor is invalid, 2 usage or input error.

use nirapad_audit_core::anchor::verify_anchors;
use nirapad_audit_core::chain::{verify_chain, AuditEvent, AuditRecord, ChainError};
use nirapad_audit_core::checkpoint::Checkpoint;
use serde_json::{json, Value};

pub const EXIT_VERIFIED: i32 = 0;
pub const EXIT_INVALID: i32 = 1;
pub const EXIT_INPUT: i32 = 2;

/// The result of one verification run: the summary line the CLI prints and the exit code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub checked: usize,
    pub first_invalid: String,
    pub anchors: usize,
    pub anchors_checked: String,
    pub chain_error: Option<String>,
    pub anchor_error: Option<String>,
}

impl Report {
    pub fn exit_code(&self) -> i32 {
        if self.chain_error.is_none() && self.anchor_error.is_none() {
            EXIT_VERIFIED
        } else {
            EXIT_INVALID
        }
    }

    pub fn summary_line(&self) -> String {
        format!(
            "checked={} first_invalid={} anchors={} anchors_checked={}",
            self.checked, self.first_invalid, self.anchors, self.anchors_checked
        )
    }
}

/// Verifies records already parsed. `anchors` may be empty; the secret is used only with anchors.
pub fn verify_records(records: &[AuditRecord], anchors: &[Checkpoint], secret: &[u8]) -> Report {
    let chain = verify_chain(records);
    let anchor_check = verify_anchors(records, anchors, secret);
    Report {
        checked: records.len(),
        first_invalid: match &chain {
            Ok(()) => "none".to_string(),
            Err(e) => first_invalid_seq(e).to_string(),
        },
        anchors: anchors.len(),
        anchors_checked: match &anchor_check {
            Ok(n) => format!("{n}"),
            Err(_) => "invalid".to_string(),
        },
        chain_error: chain.err().map(|e| e.to_string()),
        anchor_error: anchor_check.err().map(|e| e.to_string()),
    }
}

/// Verifies JSON-lines text. Input errors (unreadable or malformed text, anchors without a secret)
/// return Err, which the CLI maps to exit 2.
pub fn verify_text(
    chain_text: &str,
    anchors_text: Option<&str>,
    secret: &[u8],
) -> Result<Report, String> {
    let records = parse_chain(chain_text)?;
    let anchors = match anchors_text {
        Some(text) => parse_anchors(text)?,
        None => Vec::new(),
    };
    if !anchors.is_empty() && secret.is_empty() {
        return Err("AUDIT_CHECKPOINT_SECRET is required to check anchors".to_string());
    }
    Ok(verify_records(&records, &anchors, secret))
}

fn first_invalid_seq(e: &ChainError) -> u64 {
    match e {
        ChainError::Sequence { actual, .. } => *actual,
        ChainError::PrevHash { seq } | ChainError::HashMismatch { seq } => *seq,
        ChainError::Empty => 0,
    }
}

fn text(v: &Value, field: &str, line: usize) -> Result<String, String> {
    v.get(field)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("line {line}: missing text field {field}"))
}

/// Parses one audit record per non-empty line.
pub fn parse_chain(input: &str) -> Result<Vec<AuditRecord>, String> {
    let mut out = Vec::new();
    for (i, line) in input
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let n = i + 1;
        let v: Value = serde_json::from_str(line).map_err(|_| format!("line {n}: not JSON"))?;
        let seq = v
            .get("seq")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("line {n}: missing seq"))?;
        let occurred_at_unix = v
            .get("occurred_at_unix")
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("line {n}: missing occurred_at_unix"))?;
        out.push(AuditRecord {
            event: AuditEvent {
                seq,
                prev_hash: text(&v, "prev_hash", n)?,
                actor: text(&v, "actor", n)?,
                action: text(&v, "action", n)?,
                detail: text(&v, "detail", n)?,
                correlation_id: text(&v, "correlation_id", n)?,
                occurred_at_unix,
            },
            hash: text(&v, "hash", n)?,
        });
    }
    Ok(out)
}

/// Parses one anchor per non-empty line: {"last_id", "chain_head", "signature" (hex)}.
pub fn parse_anchors(input: &str) -> Result<Vec<Checkpoint>, String> {
    let mut out = Vec::new();
    for (i, line) in input
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let n = i + 1;
        let v: Value =
            serde_json::from_str(line).map_err(|_| format!("anchor line {n}: not JSON"))?;
        let last_id = v
            .get("last_id")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("anchor line {n}: missing last_id"))?;
        let signature = hex::decode(text(&v, "signature", n)?)
            .map_err(|_| format!("anchor line {n}: signature is not hex"))?;
        out.push(Checkpoint {
            last_id,
            chain_head: text(&v, "chain_head", n)?,
            signature,
        });
    }
    Ok(out)
}

/// Writes records as JSON lines in the format `parse_chain` reads.
pub fn chain_to_jsonl(records: &[AuditRecord]) -> String {
    records
        .iter()
        .map(|r| {
            json!({
                "seq": r.event.seq,
                "prev_hash": r.event.prev_hash,
                "actor": r.event.actor,
                "action": r.event.action,
                "detail": r.event.detail,
                "correlation_id": r.event.correlation_id,
                "occurred_at_unix": r.event.occurred_at_unix,
                "hash": r.hash,
            })
            .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirapad_audit_core::chain::{row_hash, GENESIS_HASH};
    use nirapad_audit_core::checkpoint::sign_checkpoint;

    fn sample(n: u64) -> Vec<AuditRecord> {
        let mut out = Vec::new();
        let mut prev = GENESIS_HASH.to_string();
        for seq in 1..=n {
            let event = AuditEvent {
                seq,
                prev_hash: prev.clone(),
                actor: "system".into(),
                action: "test".into(),
                detail: "{}".into(),
                correlation_id: "00000000-0000-4000-8000-000000000000".into(),
                occurred_at_unix: 1_800_000_000,
            };
            let hash = row_hash(&event);
            prev = hash.clone();
            out.push(AuditRecord { event, hash });
        }
        out
    }

    #[test]
    fn exported_chain_round_trips_and_verifies() {
        let records = sample(4);
        let parsed = parse_chain(&chain_to_jsonl(&records)).unwrap();
        assert_eq!(parsed.len(), 4);
        assert!(verify_chain(&parsed).is_ok());
    }

    #[test]
    fn an_edited_line_fails_verification() {
        let records = sample(3);
        let text = chain_to_jsonl(&records).replace("\"action\":\"test\"", "\"action\":\"edited\"");
        let parsed = parse_chain(&text).unwrap();
        assert!(verify_chain(&parsed).is_err());
    }

    #[test]
    fn anchors_round_trip_through_the_file_format() {
        let records = sample(3);
        let cp = sign_checkpoint(3, &records[2].hash, b"key");
        let line = json!({
            "last_id": cp.last_id,
            "chain_head": cp.chain_head,
            "signature": hex::encode(&cp.signature),
        })
        .to_string();
        let parsed = parse_anchors(&line).unwrap();
        assert_eq!(verify_anchors(&records, &parsed, b"key"), Ok(1));
    }

    #[test]
    fn malformed_input_is_refused_with_its_line() {
        assert!(parse_chain("{\"seq\":1}").unwrap_err().contains("line 1"));
        assert!(parse_chain("not json").is_err());
    }
}
