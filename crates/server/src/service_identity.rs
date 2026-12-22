//! Non-human identities with narrow scope, expiry and revocation.

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod pg;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceIdentity {
    pub id: i64,
    pub name: String,
    pub scope: String,
    pub expires_at: Option<i64>,
    pub revoked_at: Option<i64>,
    pub owner_id: i64,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ServiceIdentityError {
    #[error("invalid identity")]
    Invalid,
    #[error("identity not found")]
    NotFound,
    #[error("store unavailable")]
    Unavailable,
}

pub fn validate(name: &str, scope: &str) -> Result<(), ServiceIdentityError> {
    if !(3..=128).contains(&name.len()) || !(1..=256).contains(&scope.len()) {
        Err(ServiceIdentityError::Invalid)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_requires_name_and_scope() {
        assert_eq!(validate("", "*"), Err(ServiceIdentityError::Invalid));
        assert_eq!(validate("worker", ""), Err(ServiceIdentityError::Invalid));
        assert_eq!(validate("pipeline-worker", "dataset:rainfall"), Ok(()));
    }
}
