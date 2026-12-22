//! Access review rules (PEHCHAAN-KAVACH). Pure functions only: no I/O, no clock.
//!
//! - A review is decided by someone other than the account it covers.
//! - A review is decided once and cannot be changed afterwards.
//! - A decision after its due time is refused; the review must be escalated instead.
//! - Accounts with no login within the threshold are reported as dormant.
//! - Role pairs declared as conflicting are reported when an account holds both.

use std::collections::BTreeSet;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub id: String,
    pub subject: String,
    pub role: String,
    pub scope: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Keep,
    Revoke,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub grant: Grant,
    pub reviewer: String,
    pub due_at: i64,
    pub decision: Option<Decision>,
    pub decided_at: Option<i64>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ReviewError {
    #[error("a reviewer cannot decide a review of their own access")]
    SelfReview,
    #[error("this review already has a decision")]
    AlreadyDecided,
    #[error("the review is past its due time and must be escalated")]
    Overdue,
}

/// Open a review of one grant. `due_at` is Unix seconds.
pub fn open_review(grant: Grant, reviewer: &str, due_at: i64) -> Review {
    Review {
        grant,
        reviewer: reviewer.to_string(),
        due_at,
        decision: None,
        decided_at: None,
    }
}

/// Record a decision. Refused when the reviewer is the subject, when a decision exists,
/// or when `now` is past `due_at`.
pub fn decide(review: &mut Review, decision: Decision, now: i64) -> Result<(), ReviewError> {
    if review.reviewer == review.grant.subject {
        return Err(ReviewError::SelfReview);
    }
    if review.decision.is_some() {
        return Err(ReviewError::AlreadyDecided);
    }
    if now > review.due_at {
        return Err(ReviewError::Overdue);
    }
    review.decision = Some(decision);
    review.decided_at = Some(now);
    Ok(())
}

/// Reviews still without a decision.
pub fn undecided(reviews: &[Review]) -> Vec<&Review> {
    reviews.iter().filter(|r| r.decision.is_none()).collect()
}

/// Reviews that are undecided and past their due time at `now`.
pub fn overdue(reviews: &[Review], now: i64) -> Vec<&Review> {
    reviews
        .iter()
        .filter(|r| r.decision.is_none() && now > r.due_at)
        .collect()
}

/// Grant ids that the reviewer decided to revoke.
pub fn revocations(reviews: &[Review]) -> Vec<&str> {
    reviews
        .iter()
        .filter(|r| r.decision == Some(Decision::Revoke))
        .map(|r| r.grant.id.as_str())
        .collect()
}

/// Start of the next review cycle after `from`, given a cadence in seconds.
/// Returns `None` when the cadence is not positive.
pub fn next_cycle_due(from: i64, cadence_secs: i64) -> Option<i64> {
    if cadence_secs <= 0 {
        return None;
    }
    from.checked_add(cadence_secs)
}

/// An account is dormant when it has never logged in, or its last login is older than
/// `threshold_secs` before `now`. A last login in the future is not dormant.
pub fn is_dormant(last_login: Option<i64>, now: i64, threshold_secs: i64) -> bool {
    match last_login {
        None => true,
        Some(t) => now.saturating_sub(t) > threshold_secs,
    }
}

/// Role pairs that must not be held together, found among `roles`.
/// Each pair is returned once, in sorted order.
pub fn conflicting_roles(roles: &[&str], conflicts: &[(&str, &str)]) -> Vec<(String, String)> {
    let held: BTreeSet<&str> = roles.iter().copied().collect();
    let mut found: BTreeSet<(String, String)> = BTreeSet::new();
    for (a, b) in conflicts {
        if held.contains(a) && held.contains(b) {
            let (x, y) = if a <= b { (*a, *b) } else { (*b, *a) };
            found.insert((x.to_string(), y.to_string()));
        }
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(subject: &str) -> Grant {
        Grant {
            id: "g1".into(),
            subject: subject.into(),
            role: "data_steward".into(),
            scope: "district:1".into(),
        }
    }

    #[test]
    fn reviewer_cannot_decide_own_access() {
        let mut r = open_review(grant("alice"), "alice", 100);
        assert_eq!(
            decide(&mut r, Decision::Keep, 50),
            Err(ReviewError::SelfReview)
        );
        assert!(r.decision.is_none());
    }

    #[test]
    fn decision_is_recorded_once() {
        let mut r = open_review(grant("alice"), "bob", 100);
        assert!(decide(&mut r, Decision::Keep, 50).is_ok());
        assert_eq!(r.decided_at, Some(50));
        assert_eq!(
            decide(&mut r, Decision::Revoke, 60),
            Err(ReviewError::AlreadyDecided)
        );
        assert_eq!(r.decision, Some(Decision::Keep));
    }

    #[test]
    fn decision_after_due_time_is_refused() {
        let mut r = open_review(grant("alice"), "bob", 100);
        assert_eq!(
            decide(&mut r, Decision::Keep, 101),
            Err(ReviewError::Overdue)
        );
        assert!(decide(&mut r, Decision::Keep, 100).is_ok());
    }

    #[test]
    fn overdue_and_undecided_lists() {
        let a = open_review(grant("alice"), "bob", 100);
        let mut b = open_review(grant("carol"), "bob", 100);
        decide(&mut b, Decision::Revoke, 10).ok();
        let all = vec![a, b];
        assert_eq!(undecided(&all).len(), 1);
        assert_eq!(overdue(&all, 150).len(), 1);
        assert_eq!(overdue(&all, 50).len(), 0);
        assert_eq!(revocations(&all), vec!["g1"]);
    }

    #[test]
    fn cycle_due_rejects_non_positive_cadence() {
        assert_eq!(next_cycle_due(1000, 0), None);
        assert_eq!(next_cycle_due(1000, -5), None);
        assert_eq!(next_cycle_due(1000, 86_400), Some(87_400));
    }

    #[test]
    fn dormant_rules() {
        assert!(is_dormant(None, 1000, 10));
        assert!(!is_dormant(Some(995), 1000, 10));
        assert!(!is_dormant(Some(990), 1000, 10));
        assert!(is_dormant(Some(989), 1000, 10));
        assert!(!is_dormant(Some(2000), 1000, 10));
    }

    #[test]
    fn conflicting_roles_are_reported_once_in_order() {
        let found = conflicting_roles(
            &["field_officer", "admin", "data_steward"],
            &[
                ("admin", "data_steward"),
                ("data_steward", "admin"),
                ("auditor", "admin"),
            ],
        );
        assert_eq!(
            found,
            vec![("admin".to_string(), "data_steward".to_string())]
        );
    }
}
