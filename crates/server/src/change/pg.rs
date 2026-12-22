//! PostgreSQL store for change requests (migration 0024).

use nirapad_domain::change::{ChangeError, ChangeRequest, ChangeState, HistoryEntry, RiskClass};
use thiserror::Error;
use tokio_postgres::{Row, Transaction};

use crate::db::Db;

#[derive(Debug, Error, PartialEq)]
pub enum ChangeStoreError {
    #[error("change request not found")]
    NotFound,
    #[error("change rule: {0}")]
    Rule(ChangeError),
    #[error("store unavailable")]
    Unavailable,
}

/// One governed action on a change request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Approve,
    Reject,
    Schedule(i64),
    Apply,
    Verify(bool),
    Rollback,
}

pub struct PgChangeStore {
    db: Db,
}

fn unavailable<E>(_: E) -> ChangeStoreError {
    ChangeStoreError::Unavailable
}

pub fn risk_label(r: RiskClass) -> &'static str {
    match r {
        RiskClass::Low => "low",
        RiskClass::Standard => "standard",
        RiskClass::High => "high",
    }
}

fn parse_risk(s: &str) -> Result<RiskClass, ChangeStoreError> {
    match s {
        "low" => Ok(RiskClass::Low),
        "standard" => Ok(RiskClass::Standard),
        "high" => Ok(RiskClass::High),
        _ => Err(ChangeStoreError::Unavailable),
    }
}

pub fn state_label(s: ChangeState) -> &'static str {
    match s {
        ChangeState::Proposed => "proposed",
        ChangeState::Approved => "approved",
        ChangeState::Scheduled => "scheduled",
        ChangeState::Applied => "applied",
        ChangeState::Verified => "verified",
        ChangeState::RolledBack => "rolled_back",
        ChangeState::Rejected => "rejected",
        ChangeState::Expired => "expired",
    }
}

fn parse_state(s: &str) -> Result<ChangeState, ChangeStoreError> {
    Ok(match s {
        "proposed" => ChangeState::Proposed,
        "approved" => ChangeState::Approved,
        "scheduled" => ChangeState::Scheduled,
        "applied" => ChangeState::Applied,
        "verified" => ChangeState::Verified,
        "rolled_back" => ChangeState::RolledBack,
        "rejected" => ChangeState::Rejected,
        "expired" => ChangeState::Expired,
        _ => return Err(ChangeStoreError::Unavailable),
    })
}

impl PgChangeStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, ChangeStoreError> {
        self.db.get().await.map_err(unavailable)
    }

    /// Loads a request and its history inside the transaction. `lock` takes a row lock.
    async fn load(
        tx: &Transaction<'_>,
        id: i64,
        lock: bool,
    ) -> Result<ChangeRequest, ChangeStoreError> {
        let sql = if lock {
            "SELECT requester_id, risk, state, expires_at, scheduled_at, last_verify_ok
               FROM change_requests WHERE id = $1 FOR UPDATE"
        } else {
            "SELECT requester_id, risk, state, expires_at, scheduled_at, last_verify_ok
               FROM change_requests WHERE id = $1"
        };
        let row: Row = tx
            .query_opt(sql, &[&id])
            .await
            .map_err(unavailable)?
            .ok_or(ChangeStoreError::NotFound)?;
        let approvers: Vec<i64> = tx
            .query(
                "SELECT approver_id FROM change_approvers WHERE change_id = $1
                  ORDER BY approved_at, approver_id",
                &[&id],
            )
            .await
            .map_err(unavailable)?
            .iter()
            .map(|r| r.get(0))
            .collect();
        let history: Vec<HistoryEntry> = tx
            .query(
                "SELECT state, actor_id, at FROM change_events WHERE change_id = $1 ORDER BY id",
                &[&id],
            )
            .await
            .map_err(unavailable)?
            .iter()
            .map(|r| {
                Ok(HistoryEntry {
                    state: parse_state(r.get::<_, &str>(0))?,
                    actor: r.get(1),
                    at: r.get(2),
                })
            })
            .collect::<Result<_, ChangeStoreError>>()?;
        Ok(ChangeRequest {
            id,
            requester: row.get(0),
            risk: parse_risk(row.get::<_, &str>(1))?,
            state: parse_state(row.get::<_, &str>(2))?,
            approvers,
            expires_at: row.get(3),
            scheduled_at: row.get(4),
            last_verify_ok: row.get(5),
            history,
        })
    }

    /// Proposes a change. Returns its id.
    pub async fn propose(
        &self,
        requester: i64,
        risk: RiskClass,
        now: i64,
        window_secs: i64,
    ) -> Result<i64, ChangeStoreError> {
        let draft = ChangeRequest::propose(0, requester, risk, now, window_secs)
            .map_err(ChangeStoreError::Rule)?;
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        let row = tx
            .query_one(
                "INSERT INTO change_requests (requester_id, risk, state, expires_at)
                 VALUES ($1, $2, 'proposed', $3) RETURNING id",
                &[&requester, &risk_label(risk), &draft.expires_at],
            )
            .await
            .map_err(unavailable)?;
        let id: i64 = row.get(0);
        tx.execute(
            "INSERT INTO change_events (change_id, state, actor_id, at)
             VALUES ($1, 'proposed', $2, $3)",
            &[&id, &requester, &now],
        )
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(id)
    }

    /// Reads a request without changing it.
    pub async fn get(&self, id: i64) -> Result<ChangeRequest, ChangeStoreError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        let req = Self::load(&tx, id, false).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(req)
    }

    /// Applies one command under a row lock. The domain rules decide. Whatever they changed is
    /// written back, including an expiry, which is recorded even though the command is refused.
    pub async fn act(
        &self,
        id: i64,
        actor: i64,
        cmd: Command,
        now: i64,
    ) -> Result<ChangeRequest, ChangeStoreError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        let mut req = Self::load(&tx, id, true).await?;
        let before_history = req.history.len();
        let before_approvers = req.approvers.len();

        let outcome: Result<(), ChangeError> = match cmd {
            Command::Approve => req.approve(actor, now).map(|_| ()),
            Command::Reject => req.reject(actor, now),
            Command::Schedule(at) => req.schedule(actor, at, now),
            Command::Apply => req.apply(actor, now),
            Command::Verify(ok) => req.verify(actor, ok, now),
            Command::Rollback => req.rollback(actor, now),
        };

        // The domain changes state only on success, or when it records an expiry and refuses.
        tx.execute(
            "UPDATE change_requests SET state = $2, scheduled_at = $3, last_verify_ok = $4
              WHERE id = $1",
            &[
                &id,
                &state_label(req.state),
                &req.scheduled_at,
                &req.last_verify_ok,
            ],
        )
        .await
        .map_err(unavailable)?;
        for approver in &req.approvers[before_approvers..] {
            tx.execute(
                "INSERT INTO change_approvers (change_id, approver_id, approved_at)
                 VALUES ($1, $2, $3)",
                &[&id, approver, &now],
            )
            .await
            .map_err(unavailable)?;
        }
        for h in &req.history[before_history..] {
            tx.execute(
                "INSERT INTO change_events (change_id, state, actor_id, at)
                 VALUES ($1, $2, $3, $4)",
                &[&id, &state_label(h.state), &h.actor, &h.at],
            )
            .await
            .map_err(unavailable)?;
        }
        tx.commit().await.map_err(unavailable)?;
        outcome.map_err(ChangeStoreError::Rule)?;
        Ok(req)
    }
}
