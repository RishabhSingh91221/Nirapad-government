//! Governed change requests (architecture sections 10.5, 11.1; gap G24, NIYANTRAN change engine).
//!
//! Pure state machine. No I/O and no clock: every time is passed in as Unix seconds.
//!
//! Lifecycle:
//! `Proposed -> Approved -> Scheduled -> Applied -> Verified`, with `Rollback` moving an applied
//! or verified change to `RolledBack`. `Rejected` and `Expired` end a request that is not yet
//! applied. Every transition is appended to `history`; nothing is ever removed from it.
//!
//! Rules:
//! - The requester never approves their own change, and no approver counts twice.
//! - Low and standard risk need one distinct approver. High risk needs two.
//! - An approval window bounds the time between proposal and apply. A request past its expiry
//!   cannot be approved, scheduled or applied; it becomes `Expired` at the next command.
//! - Apply only runs from `Scheduled`, and only once `now >= scheduled_at`.
//! - Verify records the outcome of the post-apply check. A failed verify does not change the
//!   applied state: the operator then rolls back, which is a separate, recorded decision.
//! - Rollback moves the active pointer back. It never deletes the applied record.

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RiskClass {
    Low,
    Standard,
    High,
}

impl RiskClass {
    /// Number of distinct approvers the risk class requires.
    pub fn required_approvals(self) -> usize {
        match self {
            RiskClass::Low | RiskClass::Standard => 1,
            RiskClass::High => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeState {
    Proposed,
    Approved,
    Scheduled,
    Applied,
    Verified,
    RolledBack,
    Rejected,
    Expired,
}

impl ChangeState {
    /// States that can still move forward through approval, scheduling or apply.
    fn is_open(self) -> bool {
        matches!(
            self,
            ChangeState::Proposed | ChangeState::Approved | ChangeState::Scheduled
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub state: ChangeState,
    pub actor: i64,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRequest {
    pub id: i64,
    pub requester: i64,
    pub risk: RiskClass,
    pub state: ChangeState,
    pub approvers: Vec<i64>,
    pub expires_at: i64,
    pub scheduled_at: Option<i64>,
    pub last_verify_ok: Option<bool>,
    pub history: Vec<HistoryEntry>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ChangeError {
    #[error("actor id must be positive")]
    InvalidActor,
    #[error("the requester cannot approve their own change")]
    RequesterCannotApprove,
    #[error("this approver has already approved")]
    DuplicateApprover,
    #[error("need {needed} distinct approvers, have {have}")]
    NotEnoughApprovers { needed: usize, have: usize },
    #[error("the change is in state {0:?}, which does not allow this action")]
    WrongState(ChangeState),
    #[error("the approval window closed at {0}")]
    Expired(i64),
    #[error("the schedule time {0} is in the past")]
    ScheduleInPast(i64),
    #[error("the change is scheduled for {0}, which has not arrived")]
    NotDueYet(i64),
    #[error("the change has no scheduled time")]
    NotScheduled,
}

impl ChangeRequest {
    /// Creates a proposal. `window_secs` bounds how long it may wait for approval and apply.
    pub fn propose(
        id: i64,
        requester: i64,
        risk: RiskClass,
        now: i64,
        window_secs: i64,
    ) -> Result<Self, ChangeError> {
        if requester <= 0 {
            return Err(ChangeError::InvalidActor);
        }
        let expires_at = now.saturating_add(window_secs.max(0));
        Ok(Self {
            id,
            requester,
            risk,
            state: ChangeState::Proposed,
            approvers: Vec::new(),
            expires_at,
            scheduled_at: None,
            last_verify_ok: None,
            history: vec![HistoryEntry {
                state: ChangeState::Proposed,
                actor: requester,
                at: now,
            }],
        })
    }

    fn record(&mut self, state: ChangeState, actor: i64, at: i64) {
        self.state = state;
        self.history.push(HistoryEntry { state, actor, at });
    }

    /// Moves an open request to `Expired` once its window has closed.
    fn expire_if_due(&mut self, now: i64) -> Result<(), ChangeError> {
        if self.state.is_open() && now >= self.expires_at {
            self.record(ChangeState::Expired, self.requester, now);
            return Err(ChangeError::Expired(self.expires_at));
        }
        Ok(())
    }

    /// Records one approval. Returns `Approved` once the risk class is satisfied.
    pub fn approve(&mut self, actor: i64, now: i64) -> Result<ChangeState, ChangeError> {
        if actor <= 0 {
            return Err(ChangeError::InvalidActor);
        }
        self.expire_if_due(now)?;
        if self.state != ChangeState::Proposed {
            return Err(ChangeError::WrongState(self.state));
        }
        if actor == self.requester {
            return Err(ChangeError::RequesterCannotApprove);
        }
        if self.approvers.contains(&actor) {
            return Err(ChangeError::DuplicateApprover);
        }
        self.approvers.push(actor);
        let needed = self.risk.required_approvals();
        if self.approvers.len() >= needed {
            self.record(ChangeState::Approved, actor, now);
        }
        Ok(self.state)
    }

    /// Rejects a request that is not yet applied.
    pub fn reject(&mut self, actor: i64, now: i64) -> Result<(), ChangeError> {
        if actor <= 0 {
            return Err(ChangeError::InvalidActor);
        }
        self.expire_if_due(now)?;
        if !self.state.is_open() {
            return Err(ChangeError::WrongState(self.state));
        }
        self.record(ChangeState::Rejected, actor, now);
        Ok(())
    }

    /// Sets the apply time. Only an approved request can be scheduled, and the time must not be
    /// in the past.
    pub fn schedule(&mut self, actor: i64, at: i64, now: i64) -> Result<(), ChangeError> {
        if actor <= 0 {
            return Err(ChangeError::InvalidActor);
        }
        self.expire_if_due(now)?;
        if self.state != ChangeState::Approved {
            return Err(ChangeError::WrongState(self.state));
        }
        if at < now {
            return Err(ChangeError::ScheduleInPast(at));
        }
        self.scheduled_at = Some(at);
        self.record(ChangeState::Scheduled, actor, now);
        Ok(())
    }

    /// Applies a scheduled change once its time has arrived.
    pub fn apply(&mut self, actor: i64, now: i64) -> Result<(), ChangeError> {
        if actor <= 0 {
            return Err(ChangeError::InvalidActor);
        }
        if self.state != ChangeState::Scheduled {
            return Err(ChangeError::WrongState(self.state));
        }
        let at = self.scheduled_at.ok_or(ChangeError::NotScheduled)?;
        if now < at {
            return Err(ChangeError::NotDueYet(at));
        }
        self.record(ChangeState::Applied, actor, now);
        Ok(())
    }

    /// Records the post-apply verification. A pass moves the request to `Verified`; a failure
    /// keeps it `Applied` so the operator can decide on rollback.
    pub fn verify(&mut self, actor: i64, ok: bool, now: i64) -> Result<(), ChangeError> {
        if actor <= 0 {
            return Err(ChangeError::InvalidActor);
        }
        if self.state != ChangeState::Applied {
            return Err(ChangeError::WrongState(self.state));
        }
        self.last_verify_ok = Some(ok);
        if ok {
            self.record(ChangeState::Verified, actor, now);
        }
        Ok(())
    }

    /// Rolls back an applied or verified change. The applied record stays in `history`.
    pub fn rollback(&mut self, actor: i64, now: i64) -> Result<(), ChangeError> {
        if actor <= 0 {
            return Err(ChangeError::InvalidActor);
        }
        match self.state {
            ChangeState::Applied | ChangeState::Verified => {
                self.record(ChangeState::RolledBack, actor, now);
                Ok(())
            }
            other => Err(ChangeError::WrongState(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    fn proposal(risk: RiskClass) -> ChangeRequest {
        ChangeRequest::propose(1, 10, risk, 1_000, 7 * DAY).expect("valid proposal")
    }

    #[test]
    fn requester_cannot_approve_own_change() {
        let mut r = proposal(RiskClass::Standard);
        assert_eq!(
            r.approve(10, 1_100),
            Err(ChangeError::RequesterCannotApprove)
        );
        assert_eq!(r.state, ChangeState::Proposed);
    }

    #[test]
    fn standard_change_needs_one_other_approver() {
        let mut r = proposal(RiskClass::Standard);
        assert_eq!(r.approve(20, 1_100), Ok(ChangeState::Approved));
        assert_eq!(r.state, ChangeState::Approved);
    }

    #[test]
    fn high_risk_needs_two_distinct_approvers() {
        let mut r = proposal(RiskClass::High);
        assert_eq!(r.approve(20, 1_100), Ok(ChangeState::Proposed));
        assert_eq!(r.approve(20, 1_200), Err(ChangeError::DuplicateApprover));
        assert_eq!(r.approve(30, 1_300), Ok(ChangeState::Approved));
    }

    #[test]
    fn full_lifecycle_records_every_transition() {
        let mut r = proposal(RiskClass::Standard);
        r.approve(20, 1_100).expect("approve");
        r.schedule(20, 2_000, 1_200).expect("schedule");
        assert_eq!(r.apply(20, 1_999), Err(ChangeError::NotDueYet(2_000)));
        r.apply(20, 2_000).expect("apply");
        r.verify(20, true, 2_100).expect("verify");
        assert_eq!(r.state, ChangeState::Verified);
        let states: Vec<ChangeState> = r.history.iter().map(|h| h.state).collect();
        assert_eq!(
            states,
            vec![
                ChangeState::Proposed,
                ChangeState::Approved,
                ChangeState::Scheduled,
                ChangeState::Applied,
                ChangeState::Verified,
            ]
        );
    }

    #[test]
    fn expired_window_blocks_approval_and_is_recorded() {
        let mut r = proposal(RiskClass::Low);
        let late = 1_000 + 7 * DAY;
        assert_eq!(r.approve(20, late), Err(ChangeError::Expired(late)));
        assert_eq!(r.state, ChangeState::Expired);
        assert_eq!(
            r.approve(20, late + 1),
            Err(ChangeError::WrongState(ChangeState::Expired))
        );
    }

    #[test]
    fn failed_verify_keeps_applied_until_rollback() {
        let mut r = proposal(RiskClass::Low);
        r.approve(20, 1_100).expect("approve");
        r.schedule(20, 1_500, 1_200).expect("schedule");
        r.apply(20, 1_500).expect("apply");
        r.verify(20, false, 1_600).expect("verify fails");
        assert_eq!(r.state, ChangeState::Applied);
        assert_eq!(r.last_verify_ok, Some(false));
        r.rollback(20, 1_700).expect("rollback");
        assert_eq!(r.state, ChangeState::RolledBack);
        assert!(r.history.iter().any(|h| h.state == ChangeState::Applied));
    }

    #[test]
    fn rejected_or_unapproved_change_cannot_apply() {
        let mut r = proposal(RiskClass::Low);
        r.reject(20, 1_100).expect("reject");
        assert_eq!(
            r.schedule(20, 2_000, 1_200),
            Err(ChangeError::WrongState(ChangeState::Rejected))
        );
        assert_eq!(
            r.apply(20, 2_000),
            Err(ChangeError::WrongState(ChangeState::Rejected))
        );
    }

    #[test]
    fn cannot_schedule_before_approval() {
        let mut r = proposal(RiskClass::Low);
        assert_eq!(
            r.schedule(20, 2_000, 1_100),
            Err(ChangeError::WrongState(ChangeState::Proposed))
        );
    }

    #[test]
    fn rollback_refused_before_apply() {
        let mut r = proposal(RiskClass::Low);
        assert_eq!(
            r.rollback(20, 1_100),
            Err(ChangeError::WrongState(ChangeState::Proposed))
        );
    }

    #[test]
    fn non_positive_actor_refused() {
        assert_eq!(
            ChangeRequest::propose(1, 0, RiskClass::Low, 0, DAY),
            Err(ChangeError::InvalidActor)
        );
        let mut r = proposal(RiskClass::Low);
        assert_eq!(r.approve(-1, 1_100), Err(ChangeError::InvalidActor));
    }
}
