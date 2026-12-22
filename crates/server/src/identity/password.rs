//! Argon2id password hashing (DEC-007). Minimum 12 characters.

use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Algorithm, Argon2, Params, Version,
};
use password_hash::rand_core::OsRng;
use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum PasswordError {
    #[error("password too short (minimum 12 characters)")]
    TooShort,
    #[error("hash failed")]
    HashFailed,
    #[error("verify failed")]
    VerifyFailed,
}

const MIN_LEN: usize = 12;

fn argon2() -> Argon2<'static> {
    // OWASP recommended parameters for interactive logins (m=19456 KiB, t=2, p=1)
    let params = Params::new(19456, 2, 1, None).expect("valid argon2 params");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

pub fn hash_password(plain: &str) -> Result<String, PasswordError> {
    if plain.chars().count() < MIN_LEN {
        return Err(PasswordError::TooShort);
    }
    let salt = SaltString::generate(&mut OsRng);
    argon2()
        .hash_password(plain.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|_| PasswordError::HashFailed)
}

pub fn verify_password(plain: &str, hash: &str) -> Result<(), PasswordError> {
    if plain.chars().count() < MIN_LEN {
        return Err(PasswordError::TooShort);
    }
    let parsed = PasswordHash::new(hash).map_err(|_| PasswordError::VerifyFailed)?;
    argon2()
        .verify_password(plain.as_bytes(), &parsed)
        .map_err(|_| PasswordError::VerifyFailed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let h = hash_password("correct horse battery staple").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password("correct horse battery staple", &h).is_ok());
        assert!(verify_password("wrong password!!", &h).is_err());
    }

    #[test]
    fn short_refused() {
        assert_eq!(hash_password("short"), Err(PasswordError::TooShort));
    }
}
