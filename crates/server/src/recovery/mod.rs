//! Passkey recovery (spec 4.4). A holder who lost their device gets a single-use token from an
//! administrator other than themselves. Redeeming it revokes every passkey and session of the
//! account in one transaction. Nothing here creates a session or relaxes a check: sign-in still
//! needs password and TOTP, and privileged actions still need a fresh passkey.

use crate::db::Db;
use crate::identity::session::{hash_token, issue_token};

/// A token is valid this long after it is issued.
pub const TTL_SECS: i64 = 1_800;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RecoveryError {
    #[error("an administrator cannot issue recovery for their own account")]
    SameAccount,
    #[error("recovery token is invalid, used, or expired")]
    Invalid,
    #[error("store unavailable")]
    Unavailable,
}

fn unavailable<E: std::fmt::Debug>(e: E) -> RecoveryError {
    eprintln!("recovery store error: {e:?}");
    RecoveryError::Unavailable
}

/// Issues a token for `account`. Returns the token; only its hash is stored.
pub async fn issue(
    db: &Db,
    issuer: i64,
    account: i64,
    now: i64,
) -> Result<(String, i64), RecoveryError> {
    if issuer == account {
        return Err(RecoveryError::SameAccount);
    }
    let (token, token_hash) = issue_token();
    let expires_at = now + TTL_SECS;
    let c = db.get().await.map_err(unavailable)?;
    c.execute(
        "INSERT INTO passkey_recoveries (account_id, issued_by, token_hash, issued_at, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
        &[&account, &issuer, &token_hash, &now, &expires_at],
    )
    .await
    .map_err(unavailable)?;
    Ok((token, expires_at))
}

/// Redeems a token for `account` once. In the same transaction every passkey and session of the
/// account is revoked. The caller has already checked the account's password.
pub async fn redeem(db: &Db, token: &str, account: i64, now: i64) -> Result<(), RecoveryError> {
    let token_hash = hash_token(token);
    let mut c = db.get().await.map_err(unavailable)?;
    let tx = c.transaction().await.map_err(unavailable)?;
    let spent = tx
        .query_opt(
            "UPDATE passkey_recoveries SET redeemed_at = $3::bigint
              WHERE token_hash = $1 AND account_id = $2
                AND redeemed_at IS NULL AND expires_at > $3::bigint
          RETURNING id",
            &[&token_hash, &account, &now],
        )
        .await
        .map_err(unavailable)?;
    if spent.is_none() {
        return Err(RecoveryError::Invalid);
    }
    tx.execute(
        "UPDATE passkeys SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL",
        &[&account],
    )
    .await
    .map_err(unavailable)?;
    tx.execute(
        "UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL",
        &[&account],
    )
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(())
}
