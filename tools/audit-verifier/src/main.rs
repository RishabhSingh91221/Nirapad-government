//! Standalone audit verifier CLI (spec 11.2). Logic lives in the library (lib.rs).
//!
//! Usage:
//!   nirapad-audit-verifier --chain chain.jsonl [--anchors anchors.jsonl]
//!   nirapad-audit-verifier --smoke
//! Exit codes: 0 verified, 1 the chain or an anchor is invalid, 2 usage or input error.
//! The anchor secret comes from AUDIT_CHECKPOINT_SECRET and is never printed.

use std::process::exit;

use nirapad_audit_core::chain::{row_hash, AuditEvent, AuditRecord, GENESIS_HASH};
use nirapad_audit_verifier::{verify_records, verify_text, EXIT_INPUT};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 2 && args[1] == "--smoke" {
        smoke();
        return;
    }
    let Some(chain_path) = arg(&args, "--chain") else {
        eprintln!("usage: nirapad-audit-verifier --chain chain.jsonl [--anchors anchors.jsonl]");
        exit(EXIT_INPUT);
    };
    let chain_text = read_or_exit(&chain_path);
    let anchors_text = arg(&args, "--anchors").map(|path| read_or_exit(&path));
    let secret = std::env::var("AUDIT_CHECKPOINT_SECRET").unwrap_or_default();
    match verify_text(&chain_text, anchors_text.as_deref(), secret.as_bytes()) {
        Ok(report) => {
            println!("{}", report.summary_line());
            if let Some(e) = &report.chain_error {
                eprintln!("chain: {e}");
            }
            if let Some(e) = &report.anchor_error {
                eprintln!("anchors: {e}");
            }
            exit(report.exit_code());
        }
        Err(e) => {
            eprintln!("error: {e}");
            exit(EXIT_INPUT);
        }
    }
}

fn smoke() {
    let event = AuditEvent {
        seq: 1,
        prev_hash: GENESIS_HASH.to_string(),
        actor: "system".into(),
        action: "smoke".into(),
        detail: "{}".into(),
        correlation_id: "00000000-0000-4000-8000-000000000000".into(),
        occurred_at_unix: 0,
    };
    let hash = row_hash(&event);
    let report = verify_records(&[AuditRecord { event, hash }], &[], b"");
    println!("{}", report.summary_line());
    exit(report.exit_code());
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn read_or_exit(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|_| {
        eprintln!("error: cannot read {path}");
        exit(EXIT_INPUT)
    })
}
