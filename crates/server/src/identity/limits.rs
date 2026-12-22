//! Login limits on PostgreSQL (`login_attempts`). Counts failed attempts in a sliding window,
//! per account and per client address. Survives restarts and works across instances.

use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::db::Db;
use crate::identity::sessions::SessionStoreError;

pub const WINDOW_SECS: i64 = 900;
pub const MAX_FAILURES_PER_ACCOUNT: i64 = 5;
pub const MAX_FAILURES_PER_ADDRESS: i64 = 20;
/// Smallest accepted key for `LOGIN_LIMIT_KEY`, in bytes.
pub const MIN_KEY_BYTES: usize = 32;

/// Keyed digest of an account key (normalised email, or `mfa:` + email). The database stores
/// only this digest, never the address, so a copy of `login_attempts` does not reveal who
/// tried to sign in (review defect L9). The key must be stable across restarts and instances,
/// otherwise the per-account window resets.
pub fn account_digest(login_key: &[u8], account_key: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(login_key).expect("hmac accepts any key length");
    mac.update(b"nirapad:login-account:v1\n");
    mac.update(account_key.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub async fn failures(
    db: &Db,
    column: &str,
    key: &str,
    now: i64,
) -> Result<i64, SessionStoreError> {
    let c = db.get().await.map_err(|_| SessionStoreError::Query)?;
    // `column` is one of two fixed internal names, never user input.
    let sql = format!(
        "SELECT count(*) FROM login_attempts
         WHERE {column} = $1 AND success = false AND attempted_at > to_timestamp($2::bigint)"
    );
    let since = now - WINDOW_SECS;
    Ok(c.query_one(&sql, &[&key, &since])
        .await
        .map_err(|_| SessionStoreError::Query)?
        .get(0))
}

pub async fn record(
    db: &Db,
    account_key: &str,
    client_addr: &str,
    success: bool,
    now: i64,
) -> Result<(), SessionStoreError> {
    let c = db.get().await.map_err(|_| SessionStoreError::Query)?;
    c.execute(
        "INSERT INTO login_attempts (account_key, client_addr, success, attempted_at)
         VALUES ($1, $2, $3, to_timestamp($4::bigint))",
        &[&account_key, &client_addr, &success, &now],
    )
    .await
    .map_err(|_| SessionStoreError::Query)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";

    #[test]
    fn digest_is_stable_keyed_and_hides_the_address() {
        let a = account_digest(KEY, "asha@example.org");
        assert_eq!(a, account_digest(KEY, "asha@example.org"));
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!a.contains("asha"));
        assert_ne!(a, account_digest(KEY, "ravi@example.org"));
        // A different key gives a different digest for the same address.
        let other = b"fedcba9876543210fedcba9876543210";
        assert_ne!(a, account_digest(other, "asha@example.org"));
    }

    #[test]
    fn mfa_and_sign_in_keys_do_not_collide() {
        let sign_in = account_digest(KEY, "asha@example.org");
        let mfa = account_digest(KEY, "mfa:asha@example.org");
        assert_ne!(sign_in, mfa);
    }
}
