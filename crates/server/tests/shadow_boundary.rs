//! Shadow-boundary tests: no route, handler, enum, or credential can dispatch.

use std::fs;
use std::path::PathBuf;

use nirapad_domain::alert::{state_label, AlertState};
use nirapad_server::authz::policy::RoutePolicy;

const FORBIDDEN: &[&str] = &["dispatch", "/sms", "webhook", "send_alert", "push_notify"];

#[test]
fn policy_has_no_dispatch_routes() {
    for e in RoutePolicy::all() {
        let p = e.path.to_ascii_lowercase();
        for tok in FORBIDDEN {
            assert!(
                !p.contains(tok),
                "forbidden token '{}' in policy path {}",
                tok,
                e.path
            );
        }
    }
}

#[test]
fn alert_states_are_shadow_only() {
    let states = [
        AlertState::Draft,
        AlertState::PendingApproval,
        AlertState::ApprovedShadow,
        AlertState::Rejected,
        AlertState::Superseded,
        AlertState::Expired,
    ];
    for s in states {
        let label = state_label(s);
        assert!(!label.contains("dispatch"));
        assert!(!label.contains("sent"));
    }
}

#[test]
fn source_routes_have_no_dispatch() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut offenders = Vec::new();
    scan(&root, &mut offenders);
    assert!(
        offenders.is_empty(),
        "dispatch-related routes in source:\n{}",
        offenders.join("\n")
    );
}

fn scan(dir: &PathBuf, offenders: &mut Vec<String>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan(&path, offenders);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap_or_default();
        for (i, line) in text.lines().enumerate() {
            let l = line.to_ascii_lowercase();
            if !(l.contains(".route(") || l.contains("path:")) {
                continue;
            }
            for tok in FORBIDDEN {
                if l.contains(tok) && !l.contains("false") && !l.contains("no ") {
                    offenders.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
                }
            }
        }
    }
}

#[test]
fn shadow_banner_declares_no_dispatch() {
    let banner = nirapad_server::http::shadow_banner();
    assert_eq!(banner["dispatch"], false);
    assert_eq!(banner["mode"], "phase0-shadow");
}
