//! Server-side sessions on PostgreSQL (`sessions`). Only the SHA-256 of the token is stored.
//! Roles are read from `user_roles` on every request, so a privilege change applies at once.

use crate::authz::rbac::Role;
use crate::db::{Db, DbError};

#[derive(Debug, Clone)]
pub struct SessionRow {
    pub id: i64,
    pub account_id: i64,
    pub csrf_token: String,
    pub step_up_at: Option<i64>,
    pub step_up_action: Option<String>,
    pub mfa_verified: bool,
    pub roles: Vec<Role>,
}

#[derive(Debug, thiserror::Error)]
pub enum SessionStoreError {
    #[error("database error")]
    Db(#[from] DbError),
    #[error("database query failed")]
    Query,
}

async fn client(db: &Db) -> Result<deadpool_postgres::Object, SessionStoreError> {
    db.get()
        .await
        .map_err(|_| SessionStoreError::Db(DbError::Unavailable))
}

#[allow(clippy::too_many_arguments)]
pub async fn create(
    db: &Db,
    account_id: i64,
    token_hash: &str,
    csrf_token: &str,
    mfa_verified: bool,
    now: i64,
    ttl_secs: i64,
    client_addr: &str,
) -> Result<i64, SessionStoreError> {
    let c = client(db).await?;
    let row = c
        .query_one(
            "INSERT INTO sessions (user_id, token_hash, csrf_token, mfa_verified, created_at, expires_at, client_addr)
             VALUES ($1, $2, $3, $4, to_timestamp($5::bigint), to_timestamp($6::bigint), $7)
             RETURNING id",
            &[&account_id, &token_hash, &csrf_token, &mfa_verified, &now, &(now + ttl_secs), &client_addr],
        )
        .await
        .map_err(|_| SessionStoreError::Query)?;
    Ok(row.get(0))
}

/// Returns the live session for this token hash, or `None` if it is unknown, revoked,
/// expired, or belongs to a deactivated account.
pub async fn find_active(
    db: &Db,
    token_hash: &str,
    now: i64,
) -> Result<Option<SessionRow>, SessionStoreError> {
    let c = client(db).await?;
    let row = c
        .query_opt(
            "SELECT s.id, s.user_id, s.csrf_token, s.mfa_verified,
                    EXTRACT(EPOCH FROM s.step_up_at)::bigint AS step_up_unix, s.step_up_action
             FROM sessions s
             JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = $1
               AND s.revoked_at IS NULL
               AND s.expires_at > to_timestamp($2::bigint)
               AND u.is_active",
            &[&token_hash, &now],
        )
        .await
        .map_err(|error| {
            eprintln!("find_active session query failed: {error:?}");
            SessionStoreError::Query
        })?;
    let Some(r) = row else {
        return Ok(None);
    };
    let account_id: i64 = r.get("user_id");
    let roles = c
        .query(
            "SELECT role FROM user_roles WHERE user_id = $1",
            &[&account_id],
        )
        .await
        .map_err(|_| SessionStoreError::Query)?
        .iter()
        .filter_map(|x| Role::parse(x.get::<_, &str>(0)))
        .collect();
    Ok(Some(SessionRow {
        id: r.get("id"),
        account_id,
        csrf_token: r.get("csrf_token"),
        mfa_verified: r.get("mfa_verified"),
        step_up_at: r.get("step_up_unix"),
        step_up_action: r.get("step_up_action"),
        roles,
    }))
}

pub async fn revoke(db: &Db, token_hash: &str) -> Result<(), SessionStoreError> {
    let c = client(db).await?;
    c.execute(
        "UPDATE sessions SET revoked_at = now() WHERE token_hash = $1 AND revoked_at IS NULL",
        &[&token_hash],
    )
    .await
    .map_err(|_| SessionStoreError::Query)?;
    Ok(())
}

pub async fn mark_mfa_verified(db: &Db, session_id: i64) -> Result<(), SessionStoreError> {
    let c = client(db).await?;
    c.execute(
        "UPDATE sessions SET mfa_verified = true WHERE id = $1",
        &[&session_id],
    )
    .await
    .map_err(|_| SessionStoreError::Query)?;
    Ok(())
}

/// Records a fresh passkey assertion for this session (used by the passkey step-up).
pub async fn mark_step_up(
    db: &Db,
    session_id: i64,
    now: i64,
    action: &str,
) -> Result<(), SessionStoreError> {
    let c = client(db).await?;
    c.execute(
        "UPDATE sessions SET step_up_at = to_timestamp($2::bigint), step_up_action = $3 WHERE id = $1",
        &[&session_id, &now, &action],
    )
    .await
    .map_err(|_| SessionStoreError::Query)?;
    Ok(())
}

/// Atomically consumes a step-up only if the proof read by the gate is still current.
/// Concurrent requests cannot both use the same assertion.
pub async fn consume_step_up(
    db: &Db,
    session_id: i64,
    step_up_at: i64,
    action: &str,
    now: i64,
    window_secs: i64,
) -> Result<bool, SessionStoreError> {
    let c = client(db).await?;
    let updated = c
        .execute(
            "UPDATE sessions
                SET step_up_at = NULL, step_up_action = NULL
              WHERE id = $1
                AND step_up_at = to_timestamp($2::bigint)
                AND step_up_action = $3
                AND step_up_at <= to_timestamp($4::bigint)
                AND step_up_at >= to_timestamp($4::bigint)
                    - ($5::bigint::double precision * INTERVAL '1 second')",
            &[&session_id, &step_up_at, &action, &now, &window_secs],
        )
        .await
        .map_err(|_| SessionStoreError::Query)?;
    Ok(updated == 1)
}
