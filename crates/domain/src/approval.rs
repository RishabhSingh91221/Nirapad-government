//! Two-person rule for privileged changes.
//! Warning: 1 distinct approver (not the requester).
//! Emergency: 2 distinct approvers (neither is the requester).

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalKind {
    Warning,
    Emergency,
}

#[derive(Debug, Error, PartialEq)]
pub enum ApprovalError {
    #[error("requester cannot approve their own action")]
    RequesterExcluded,
    #[error("approver id already recorded")]
    DuplicateApprover,
    #[error("need {needed} distinct approvers, have {have}")]
    InsufficientApprovers { needed: usize, have: usize },
    #[error("approver id must be positive")]
    InvalidApproverId,
}

/// Validate and record an approval step.
/// `requester_id` is the person who created the draft / proposed the change.
/// `existing` are the approver ids already recorded (must be distinct).
/// `new_approver` is the candidate.
pub fn require_two_person(
    kind: ApprovalKind,
    requester_id: i64,
    existing: &[i64],
    new_approver: i64,
) -> Result<Vec<i64>, ApprovalError> {
    if new_approver <= 0 || requester_id <= 0 {
        return Err(ApprovalError::InvalidApproverId);
    }
    if new_approver == requester_id {
        return Err(ApprovalError::RequesterExcluded);
    }
    if existing.contains(&new_approver) {
        return Err(ApprovalError::DuplicateApprover);
    }
    if existing.contains(&requester_id) {
        // Defensive: requester should never appear in existing.
        return Err(ApprovalError::RequesterExcluded);
    }

    let mut next = existing.to_vec();
    next.push(new_approver);

    let needed = match kind {
        ApprovalKind::Warning => 1,
        ApprovalKind::Emergency => 2,
    };

    if next.len() > needed {
        // Extra approvals beyond the required number are not stored as part of the rule.
        // Caller may still record them for audit; the rule itself is satisfied once needed is met.
    }

    if next.len() < needed {
        return Err(ApprovalError::InsufficientApprovers {
            needed,
            have: next.len(),
        });
    }

    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warning_one_approver() {
        let r = require_two_person(ApprovalKind::Warning, 10, &[], 20).unwrap();
        assert_eq!(r, vec![20]);
    }

    #[test]
    fn emergency_needs_two() {
        assert!(matches!(
            require_two_person(ApprovalKind::Emergency, 10, &[], 20),
            Err(ApprovalError::InsufficientApprovers { needed: 2, have: 1 })
        ));
        let r = require_two_person(ApprovalKind::Emergency, 10, &[20], 30).unwrap();
        assert_eq!(r, vec![20, 30]);
    }

    #[test]
    fn requester_cannot_approve() {
        assert_eq!(
            require_two_person(ApprovalKind::Warning, 10, &[], 10),
            Err(ApprovalError::RequesterExcluded)
        );
    }

    #[test]
    fn duplicate_refused() {
        assert_eq!(
            require_two_person(ApprovalKind::Emergency, 10, &[20], 20),
            Err(ApprovalError::DuplicateApprover)
        );
    }
}
