//! Shadow alert states. No dispatched state exists (compile-time enforced).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertState {
    Draft,
    PendingApproval,
    ApprovedShadow,
    Rejected,
    Superseded,
    Expired,
}

/// Exhaustive match helper used by tests to prove no dispatch variant exists.
pub fn state_label(s: AlertState) -> &'static str {
    match s {
        AlertState::Draft => "draft",
        AlertState::PendingApproval => "pending_approval",
        AlertState::ApprovedShadow => "approved_shadow",
        AlertState::Rejected => "rejected",
        AlertState::Superseded => "superseded",
        AlertState::Expired => "expired",
        // Intentionally no Dispatched / Sent / Published variant.
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertDecision {
    Approve,
    Reject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShadowAlert {
    pub id: i64,
    pub unit_id: i64,
    pub state: AlertState,
    pub requester_id: i64,
    pub level: crate::hazard::HazardState,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_dispatch_state() {
        // If a Dispatched variant is ever added, this match will fail to compile
        // unless updated — and the architecture forbids it.
        let all = [
            AlertState::Draft,
            AlertState::PendingApproval,
            AlertState::ApprovedShadow,
            AlertState::Rejected,
            AlertState::Superseded,
            AlertState::Expired,
        ];
        for s in all {
            let _ = state_label(s);
        }
    }
}
