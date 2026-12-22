//! Break-glass access with dual control (spec section 11, decision D10).
//!
//! A super-administrator holds no standing access. A super-administrator requests a grant with a
//! reason. A different administrator approves it with a passkey step-up, inside a short approval
//! window. An approved grant lasts `GRANT_SECS`. While it lasts, the gate treats that account as
//! an administrator, and every request made under it is recorded. Approval and use are never the
//! same person: the database refuses a self-approved grant as well as the service.

use crate::db::Db;

/// How long an approved grant lasts.
pub const GRANT_SECS: i64 = 3_600;
/// How long a request waits for approval.
pub const APPROVAL_WINDOW_SECS: i64 = 900;
const REASON_MIN: usize = 10;
const REASON_MAX: usize = 1_000;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum BreakGlassError {
    #[error("reason must be 10 to 1000 characters")]
    BadReason,
    #[error("request not found")]
    NotFound,
    #[error("request is not pending, or its approval window has passed")]
    NotPending,
    #[error("the requester cannot approve their own request")]
    SameApprover,
    #[error("store unavailable")]
    Unavailable,
}

fn unavailable<E: std::fmt::Debug>(e: E) -> BreakGlassError {
    eprintln!("breakglass store error: {e:?}");
    BreakGlassError::Unavailable
}

/// Records a request. Returns the request id.
pub async fn request(
    db: &Db,
    requester: i64,
    reason: &str,
    now: i64,
) -> Result<i64, BreakGlassError> {
    let reason = reason.trim();
    let len = reason.chars().count();
    if !(REASON_MIN..=REASON_MAX).contains(&len) {
        return Err(BreakGlassError::BadReason);
    }
    let c = db.get().await.map_err(unavailable)?;
    let row = c
        .query_one(
            "INSERT INTO break_glass_requests (requested_by, reason, status, requested_at)
             VALUES ($1, $2, 'pending', $3) RETURNING id",
            &[&requester, &reason, &now],
        )
        .await
        .map_err(unavailable)?;
    Ok(row.get(0))
}

/// Approves a pending request inside its window. Returns the time the grant ends.
pub async fn approve(db: &Db, id: i64, approver: i64, now: i64) -> Result<i64, BreakGlassError> {
    let c = db.get().await.map_err(unavailable)?;
    let found = c
        .query_opt(
            "SELECT requested_by FROM break_glass_requests WHERE id = $1",
            &[&id],
        )
        .await
        .map_err(unavailable)?
        .ok_or(BreakGlassError::NotFound)?;
    let requester: i64 = found.get(0);
    if requester == approver {
        return Err(BreakGlassError::SameApprover);
    }
    let row = c
        .query_opt(
            "UPDATE break_glass_requests
                SET status = 'approved', approved_by = $2, approved_at = $3::bigint,
                    active_until = $3::bigint + $4::bigint
              WHERE id = $1 AND status = 'pending'
                AND requested_at >= $3::bigint - $5::bigint
          RETURNING active_until",
            &[&id, &approver, &now, &GRANT_SECS, &APPROVAL_WINDOW_SECS],
        )
        .await
        .map_err(unavailable)?;
    match row {
        Some(r) => Ok(r.get(0)),
        None => Err(BreakGlassError::NotPending),
    }
}

/// The id of the grant that makes this account an administrator now, if there is one.
pub async fn active_grant(db: &Db, account: i64, now: i64) -> Result<Option<i64>, BreakGlassError> {
    let c = db.get().await.map_err(unavailable)?;
    let row = c
        .query_opt(
            "SELECT id FROM break_glass_requests
              WHERE requested_by = $1 AND status = 'approved' AND active_until > $2
              ORDER BY id DESC LIMIT 1",
            &[&account, &now],
        )
        .await
        .map_err(unavailable)?;
    Ok(row.map(|r| r.get(0)))
}

/// Records one request made under a grant.
pub async fn record_use(
    db: &Db,
    grant: i64,
    account: i64,
    method: &str,
    path: &str,
    now: i64,
) -> Result<(), BreakGlassError> {
    let c = db.get().await.map_err(unavailable)?;
    c.execute(
        "INSERT INTO break_glass_uses (grant_id, account_id, method, path, used_at)
         VALUES ($1, $2, $3, $4, $5)",
        &[&grant, &account, &method, &path, &now],
    )
    .await
    .map_err(unavailable)?;
    Ok(())
}
