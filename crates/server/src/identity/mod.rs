//! Identity module (PEHCHAAN-KAVACH): accounts, passwords, sessions, MFA, login limits, redaction.

pub mod accounts;
pub mod limits;
pub mod passkeys;
pub mod password;
pub mod ratelimit;
pub mod redact;
pub mod session;
pub mod sessions;
pub mod totp;

pub use accounts::{Account, AccountError, PRIVILEGED};
pub use password::{hash_password, verify_password, PasswordError};
pub use redact::assert_no_secret_keys;
pub use session::{hash_token, is_expired, issue_token, SessionError, DEFAULT_TTL_SECS};
pub use sessions::{SessionRow, SessionStoreError};
