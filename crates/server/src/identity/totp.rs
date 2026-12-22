//! TOTP (RFC 6238) for privileged roles. Secrets are encrypted at rest with AES-256-GCM
//! under a key held only in the environment. A code's time step is recorded once,
//! so a captured code cannot be replayed (`totp_used_counters`).

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rand::RngCore;
use thiserror::Error;
use totp_rs::{Algorithm, TOTP};

pub const ISSUER: &str = "NIRAPAD";
pub const STEP_SECS: u64 = 30;
pub const SKEW_STEPS: i64 = 1;

#[derive(Debug, Error, PartialEq)]
pub enum TotpError {
    #[error("encryption key is not configured")]
    KeyMissing,
    #[error("encryption key is invalid")]
    KeyInvalid,
    #[error("sealed secret is malformed")]
    Malformed,
    #[error("code does not match")]
    Mismatch,
}

#[derive(Clone)]
pub struct TotpKey(Aes256Gcm);

impl TotpKey {
    /// Parses a base64 32-byte key. The key itself is never logged.
    pub fn from_base64(s: &str) -> Result<Self, TotpError> {
        let raw = STANDARD
            .decode(s.trim())
            .map_err(|_| TotpError::KeyInvalid)?;
        if raw.len() != 32 {
            return Err(TotpError::KeyInvalid);
        }
        Aes256Gcm::new_from_slice(&raw)
            .map(TotpKey)
            .map_err(|_| TotpError::KeyInvalid)
    }

    pub fn seal(&self, plain: &[u8]) -> Vec<u8> {
        let mut nonce = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce);
        let ct = self
            .0
            .encrypt(Nonce::from_slice(&nonce), plain)
            .expect("AES-GCM encryption does not fail for valid key and nonce");
        let mut out = nonce.to_vec();
        out.extend(ct);
        out
    }

    pub fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, TotpError> {
        if sealed.len() < 12 + 16 {
            return Err(TotpError::Malformed);
        }
        let (nonce, ct) = sealed.split_at(12);
        self.0
            .decrypt(Nonce::from_slice(nonce), ct)
            .map_err(|_| TotpError::Malformed)
    }
}

pub fn new_secret() -> Vec<u8> {
    let mut s = vec![0u8; 20];
    rand::thread_rng().fill_bytes(&mut s);
    s
}

fn totp(secret: &[u8], account: &str) -> TOTP {
    TOTP::new(
        Algorithm::SHA1,
        6,
        SKEW_STEPS as u8,
        STEP_SECS,
        secret.to_vec(),
        Some(ISSUER.to_string()),
        account.to_string(),
    )
    .expect("fixed TOTP parameters are valid")
}

/// Base32 secret for manual entry, and the otpauth:// URI for QR enrolment.
pub fn enrolment_material(secret: &[u8], account: &str) -> (String, String) {
    let t = totp(secret, account);
    (t.get_secret_base32(), t.get_url())
}

/// The code valid at a given unix time (used by tests and enrolment checks).
pub fn code_at(secret: &[u8], account: &str, time: u64) -> String {
    totp(secret, account).generate(time)
}

/// Checks `code` against the window around `now` and returns the matching time step.
/// The caller must then record that step to refuse replay.
pub fn matching_step(secret: &[u8], account: &str, code: &str, now: i64) -> Result<i64, TotpError> {
    let t = totp(secret, account);
    let base = now / STEP_SECS as i64;
    for d in -SKEW_STEPS..=SKEW_STEPS {
        let step = base + d;
        if step < 0 {
            continue;
        }
        if t.generate((step as u64) * STEP_SECS) == code {
            return Ok(step);
        }
    }
    Err(TotpError::Mismatch)
}

/// Stored TOTP state for one account: the sealed secret and whether enrolment is confirmed.
pub async fn stored(
    db: &crate::db::Db,
    user_id: i64,
) -> Result<Option<(Vec<u8>, bool)>, crate::identity::SessionStoreError> {
    let c = db
        .get()
        .await
        .map_err(|_| crate::identity::SessionStoreError::Query)?;
    let row = c
        .query_opt(
            "SELECT secret_encrypted, confirmed FROM totp_secrets WHERE user_id = $1",
            &[&user_id],
        )
        .await
        .map_err(|_| crate::identity::SessionStoreError::Query)?;
    Ok(row.map(|r| (r.get(0), r.get(1))))
}

/// Stores a new unconfirmed secret for enrolment (replaces any unconfirmed one).
pub async fn store_pending(
    db: &crate::db::Db,
    user_id: i64,
    sealed: &[u8],
) -> Result<(), crate::identity::SessionStoreError> {
    let c = db
        .get()
        .await
        .map_err(|_| crate::identity::SessionStoreError::Query)?;
    c.execute(
        "INSERT INTO totp_secrets (user_id, secret_encrypted, confirmed) VALUES ($1, $2, false)
         ON CONFLICT (user_id) DO UPDATE SET secret_encrypted = EXCLUDED.secret_encrypted,
             confirmed = false, enrolled_at = now()
         WHERE totp_secrets.confirmed = false",
        &[&user_id, &sealed],
    )
    .await
    .map_err(|_| crate::identity::SessionStoreError::Query)?;
    Ok(())
}

pub async fn confirm(
    db: &crate::db::Db,
    user_id: i64,
) -> Result<(), crate::identity::SessionStoreError> {
    let c = db
        .get()
        .await
        .map_err(|_| crate::identity::SessionStoreError::Query)?;
    c.execute(
        "UPDATE totp_secrets SET confirmed = true WHERE user_id = $1",
        &[&user_id],
    )
    .await
    .map_err(|_| crate::identity::SessionStoreError::Query)?;
    Ok(())
}

/// Records a used time step. Returns false if the step was already used (replay).
pub async fn record_step(
    db: &crate::db::Db,
    user_id: i64,
    step: i64,
) -> Result<bool, crate::identity::SessionStoreError> {
    let c = db
        .get()
        .await
        .map_err(|_| crate::identity::SessionStoreError::Query)?;
    let n = c
        .execute(
            "INSERT INTO totp_used_counters (user_id, counter) VALUES ($1, $2) ON CONFLICT DO NOTHING",
            &[&user_id, &step],
        )
        .await
        .map_err(|_| crate::identity::SessionStoreError::Query)?;
    Ok(n == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_round_trip_and_tamper_detected() {
        let key = TotpKey::from_base64(&STANDARD.encode([7u8; 32])).unwrap();
        let sealed = key.seal(b"secret-bytes");
        assert_eq!(key.open(&sealed).unwrap(), b"secret-bytes");
        let mut bad = sealed.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        assert!(key.open(&bad).is_err());
    }

    #[test]
    fn key_must_be_32_bytes() {
        assert_eq!(
            TotpKey::from_base64(&STANDARD.encode([1u8; 16])).err(),
            Some(TotpError::KeyInvalid)
        );
    }

    #[test]
    fn rfc6238_vector_sha1() {
        // RFC 6238 Appendix B: secret "12345678901234567890", T=59 -> 8-digit 94287082; 6-digit = 287082.
        let secret = b"12345678901234567890";
        let step = matching_step(secret, "a@b.in", "287082", 59).unwrap();
        assert_eq!(step, 1);
    }

    #[test]
    fn wrong_code_refused_and_window_is_one_step() {
        let secret = new_secret();
        let now = 1_800_000_000;
        let t = totp(&secret, "a@b.in");
        let next = t.generate(((now / 30 + 1) * 30) as u64);
        assert!(matching_step(&secret, "a@b.in", &next, now).is_ok());
        assert_eq!(
            matching_step(&secret, "a@b.in", "000000", now),
            Err(TotpError::Mismatch)
        );
    }
}
