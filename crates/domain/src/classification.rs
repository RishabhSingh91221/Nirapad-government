//! Data classification. Restricted and sensitive personal data are refused in Phase 0.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataClass {
    Public,
    Internal,
    Restricted,
    Sensitive,
}

#[derive(Debug, Error, PartialEq)]
pub enum ClassificationError {
    #[error("restricted data refused in Phase 0")]
    RestrictedRefused,
    #[error("sensitive data refused in Phase 0")]
    SensitiveRefused,
}

/// Phase 0: refuse Restricted and Sensitive. Public and Internal are allowed.
pub fn refuse_restricted(class: DataClass) -> Result<(), ClassificationError> {
    match class {
        DataClass::Public | DataClass::Internal => Ok(()),
        DataClass::Restricted => Err(ClassificationError::RestrictedRefused),
        DataClass::Sensitive => Err(ClassificationError::SensitiveRefused),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase0_refuses_restricted_and_sensitive() {
        assert!(refuse_restricted(DataClass::Public).is_ok());
        assert!(refuse_restricted(DataClass::Internal).is_ok());
        assert_eq!(
            refuse_restricted(DataClass::Restricted),
            Err(ClassificationError::RestrictedRefused)
        );
        assert_eq!(
            refuse_restricted(DataClass::Sensitive),
            Err(ClassificationError::SensitiveRefused)
        );
    }
}
