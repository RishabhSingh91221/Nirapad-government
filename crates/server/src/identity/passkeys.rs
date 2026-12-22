//! Passkeys (WebAuthn) for step-up on privileged actions (PEHCHAAN-KAVACH §4.6).
//!
//! Ceremony state lives in `webauthn_challenges.state_json`, keyed by a random single-use
//! handle. A ceremony is consumed atomically, so a replayed finish request is refused.
//! Credentials live in `passkeys`, with the full `Passkey` serialised in `public_key`.

use serde_json::Value;
use url::Url;
use webauthn_rs::prelude::{Passkey, Webauthn, WebauthnBuilder};

use crate::db::Db;
use crate::identity::session::issue_token;

pub const CEREMONY_TTL_SECS: i64 = 300;
pub const MAX_PASSKEYS_PER_ACCOUNT: i64 = 10;

#[derive(Debug, PartialEq, Eq)]
pub enum PasskeyError {
    Db,
    Invalid,
    NotFound,
    Limit,
}

/// Builds the relying-party configuration. The origin must be an https URL in production.
pub fn build(rp_id: &str, origin: &str) -> Result<Webauthn, PasskeyError> {
    let url = Url::parse(origin).map_err(|_| PasskeyError::Invalid)?;
    let builder = WebauthnBuilder::new(rp_id, &url).map_err(|_| PasskeyError::Invalid)?;
    builder
        .rp_name("NIRAPAD")
        .build()
        .map_err(|_| PasskeyError::Invalid)
}

pub struct Ceremony {
    pub account_id: i64,
    pub action: Option<String>,
    pub state: Value,
}

pub struct PasskeyInfo {
    pub id: i64,
    pub credential_id: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

fn conn_err(_: impl std::fmt::Debug) -> PasskeyError {
    PasskeyError::Db
}

/// Stores ceremony state and returns the handle the client must send back.
pub async fn save_ceremony(
    db: &Db,
    account_id: i64,
    purpose: &str,
    action: Option<&str>,
    state: Value,
    now: i64,
) -> Result<String, PasskeyError> {
    let handle = issue_token().0;
    let c = db.get().await.map_err(conn_err)?;
    c.execute(
        "INSERT INTO webauthn_challenges
            (user_id, challenge, purpose, action_id, expires_at, state_json)
         VALUES ($1, $2, $3, $4, to_timestamp($5::bigint), $6)",
        &[
            &account_id,
            &handle,
            &purpose,
            &action,
            &(now + CEREMONY_TTL_SECS),
            &state,
        ],
    )
    .await
    .map_err(conn_err)?;
    Ok(handle)
}

/// Consumes a ceremony atomically. Unknown, expired, reused or wrong-purpose handles all fail.
pub async fn take_ceremony(
    db: &Db,
    handle: &str,
    purpose: &str,
    now: i64,
) -> Result<Ceremony, PasskeyError> {
    let c = db.get().await.map_err(conn_err)?;
    let row = c
        .query_opt(
            "UPDATE webauthn_challenges SET consumed_at = to_timestamp($3::bigint)
              WHERE challenge = $1 AND purpose = $2 AND consumed_at IS NULL
                AND expires_at > to_timestamp($3::bigint) AND user_id IS NOT NULL
             RETURNING user_id, action_id, state_json",
            &[&handle, &purpose, &now],
        )
        .await
        .map_err(conn_err)?
        .ok_or(PasskeyError::Invalid)?;
    let state: Option<Value> = row.get(2);
    Ok(Ceremony {
        account_id: row.get(0),
        action: row.get(1),
        state: state.ok_or(PasskeyError::Invalid)?,
    })
}

/// Active (non-revoked) passkeys for an account, deserialised.
pub async fn load_active(db: &Db, account_id: i64) -> Result<Vec<(i64, Passkey)>, PasskeyError> {
    let c = db.get().await.map_err(conn_err)?;
    let rows = c
        .query(
            "SELECT id, public_key FROM passkeys
              WHERE user_id = $1 AND revoked_at IS NULL ORDER BY id",
            &[&account_id],
        )
        .await
        .map_err(conn_err)?;
    rows.iter()
        .map(|r| {
            let bytes: Vec<u8> = r.get(1);
            let pk: Passkey = serde_json::from_slice(&bytes).map_err(|_| PasskeyError::Invalid)?;
            Ok((r.get(0), pk))
        })
        .collect()
}

pub async fn store(
    db: &Db,
    account_id: i64,
    passkey: &Passkey,
    now: i64,
) -> Result<(), PasskeyError> {
    let c = db.get().await.map_err(conn_err)?;
    let count: i64 = c
        .query_one(
            "SELECT count(*) FROM passkeys WHERE user_id = $1 AND revoked_at IS NULL",
            &[&account_id],
        )
        .await
        .map_err(conn_err)?
        .get(0);
    if count >= MAX_PASSKEYS_PER_ACCOUNT {
        return Err(PasskeyError::Limit);
    }
    let cred_id = serde_json::to_value(passkey.cred_id())
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .ok_or(PasskeyError::Invalid)?;
    let bytes = serde_json::to_vec(passkey).map_err(|_| PasskeyError::Invalid)?;
    c.execute(
        "INSERT INTO passkeys (user_id, credential_id, public_key, created_at)
         VALUES ($1, $2, $3, to_timestamp($4::bigint))",
        &[&account_id, &cred_id, &bytes, &now],
    )
    .await
    .map_err(conn_err)?;
    Ok(())
}

/// Writes back the passkey after a successful assertion (updated signature counter).
pub async fn record_use(db: &Db, id: i64, passkey: &Passkey, now: i64) -> Result<(), PasskeyError> {
    let bytes = serde_json::to_vec(passkey).map_err(|_| PasskeyError::Invalid)?;
    let c = db.get().await.map_err(conn_err)?;
    c.execute(
        "UPDATE passkeys SET public_key = $2, last_used_at = to_timestamp($3::bigint) WHERE id = $1",
        &[&id, &bytes, &now],
    )
    .await
    .map_err(conn_err)?;
    Ok(())
}

pub async fn list(db: &Db, account_id: i64) -> Result<Vec<PasskeyInfo>, PasskeyError> {
    let c = db.get().await.map_err(conn_err)?;
    let rows = c
        .query(
            "SELECT id, credential_id,
                    extract(epoch FROM created_at)::bigint,
                    extract(epoch FROM last_used_at)::bigint
               FROM passkeys WHERE user_id = $1 AND revoked_at IS NULL ORDER BY id",
            &[&account_id],
        )
        .await
        .map_err(conn_err)?;
    Ok(rows
        .iter()
        .map(|r| PasskeyInfo {
            id: r.get(0),
            credential_id: r.get(1),
            created_at: r.get(2),
            last_used_at: r.get(3),
        })
        .collect())
}

/// Revokes one of the caller's own passkeys. Other accounts' ids are reported as not found.
pub async fn revoke(db: &Db, account_id: i64, id: i64, now: i64) -> Result<(), PasskeyError> {
    let c = db.get().await.map_err(conn_err)?;
    let n = c
        .execute(
            "UPDATE passkeys SET revoked_at = to_timestamp($3::bigint)
              WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
            &[&id, &account_id, &now],
        )
        .await
        .map_err(conn_err)?;
    if n == 1 {
        Ok(())
    } else {
        Err(PasskeyError::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_must_parse() {
        assert!(build("localhost", "not a url").is_err());
    }

    #[test]
    fn valid_relying_party_builds() {
        assert!(build("localhost", "https://localhost:8443").is_ok());
    }
}
