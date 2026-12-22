//! Accounts on PostgreSQL: `users`, `user_roles`, and TOTP enrolment state.
//! Passwords are stored only as Argon2id hashes. Emails are the sign-in identifier.

use thiserror::Error;
use tokio_postgres::error::SqlState;

use super::password::{hash_password, PasswordError};
use crate::authz::rbac::Role;
use crate::db::{Db, DbError};

/// Roles that require a second factor before any full session exists (§4.5).
pub const PRIVILEGED: [Role; 4] = [
    Role::Admin,
    Role::DataSteward,
    Role::ModelSteward,
    Role::AlertApprover,
];

#[derive(Debug, Error)]
pub enum AccountError {
    #[error("email already registered")]
    Duplicate,
    #[error("email is not valid")]
    InvalidEmail,
    #[error("password rejected")]
    Password(PasswordError),
    #[error("database error")]
    Db(#[from] DbError),
    #[error("database query failed")]
    Query,
}

#[derive(Debug, Clone)]
pub struct Account {
    pub id: i64,
    pub email: String,
    pub password_hash: String,
    pub is_active: bool,
    pub roles: Vec<Role>,
    pub totp_enrolled: bool,
}

impl Account {
    pub fn is_privileged(&self) -> bool {
        self.roles.iter().any(|r| PRIVILEGED.contains(r))
    }
}

pub fn normalise_email(raw: &str) -> Result<String, AccountError> {
    let s = raw.trim().to_ascii_lowercase();
    let shape_ok = s.len() <= 254
        && s.matches('@').count() == 1
        && !s.starts_with('@')
        && !s.ends_with('@')
        && s.split('@').nth(1).is_some_and(|d| d.contains('.'));
    let chars_ok = s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | '@'));
    if shape_ok && chars_ok {
        Ok(s)
    } else {
        Err(AccountError::InvalidEmail)
    }
}

async fn client(db: &Db) -> Result<deadpool_postgres::Object, AccountError> {
    db.get()
        .await
        .map_err(|_| AccountError::Db(DbError::Unavailable))
}

pub async fn create(
    db: &Db,
    email: &str,
    password: &str,
    roles: &[Role],
) -> Result<i64, AccountError> {
    let email = normalise_email(email)?;
    let hash = hash_password(password).map_err(AccountError::Password)?;
    let mut c = client(db).await?;
    let tx = c.transaction().await.map_err(|_| AccountError::Query)?;
    let row = tx
        .query_one(
            "INSERT INTO users (email, password_hash, display_name) VALUES ($1, $2, '') RETURNING id",
            &[&email, &hash],
        )
        .await
        .map_err(|e| {
            if e.code() == Some(&SqlState::UNIQUE_VIOLATION) {
                AccountError::Duplicate
            } else {
                AccountError::Query
            }
        })?;
    let id: i64 = row.get(0);
    for r in roles {
        tx.execute(
            "INSERT INTO user_roles (user_id, role) VALUES ($1, $2)",
            &[&id, &r.as_str()],
        )
        .await
        .map_err(|_| AccountError::Query)?;
    }
    tx.commit().await.map_err(|_| AccountError::Query)?;
    Ok(id)
}

async fn hydrate(
    c: &deadpool_postgres::Object,
    row: &tokio_postgres::Row,
) -> Result<Account, AccountError> {
    let id: i64 = row.get("id");
    let roles = c
        .query(
            "SELECT role FROM user_roles WHERE user_id = $1 ORDER BY role",
            &[&id],
        )
        .await
        .map_err(|_| AccountError::Query)?
        .iter()
        .filter_map(|r| Role::parse(r.get::<_, &str>(0)))
        .collect();
    let totp_enrolled: bool = c
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM totp_secrets WHERE user_id = $1 AND confirmed)",
            &[&id],
        )
        .await
        .map_err(|_| AccountError::Query)?
        .get(0);
    Ok(Account {
        id,
        email: row.get("email"),
        password_hash: row.get("password_hash"),
        is_active: row.get("is_active"),
        roles,
        totp_enrolled,
    })
}

/// Looks up an account by email. The email is normalised first; malformed input is `None`.
pub async fn find_by_email(db: &Db, email: &str) -> Result<Option<Account>, AccountError> {
    let Ok(email) = normalise_email(email) else {
        return Ok(None);
    };
    let c = client(db).await?;
    let row = c
        .query_opt(
            "SELECT id, email, password_hash, is_active FROM users WHERE email = $1",
            &[&email],
        )
        .await
        .map_err(|_| AccountError::Query)?;
    match row {
        Some(r) => Ok(Some(hydrate(&c, &r).await?)),
        None => Ok(None),
    }
}

pub async fn get(db: &Db, id: i64) -> Result<Option<Account>, AccountError> {
    let c = client(db).await?;
    let row = c
        .query_opt(
            "SELECT id, email, password_hash, is_active FROM users WHERE id = $1",
            &[&id],
        )
        .await
        .map_err(|_| AccountError::Query)?;
    match row {
        Some(r) => Ok(Some(hydrate(&c, &r).await?)),
        None => Ok(None),
    }
}

/// Deactivates or reactivates. Deactivation ends every session of the account (§8).
pub async fn set_active(db: &Db, id: i64, active: bool) -> Result<bool, AccountError> {
    let mut c = client(db).await?;
    let tx = c.transaction().await.map_err(|_| AccountError::Query)?;
    let n = tx
        .execute(
            "UPDATE users SET is_active = $2, updated_at = now() WHERE id = $1",
            &[&id, &active],
        )
        .await
        .map_err(|_| AccountError::Query)?;
    if !active {
        tx.execute(
            "UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL",
            &[&id],
        )
        .await
        .map_err(|_| AccountError::Query)?;
    }
    tx.commit().await.map_err(|_| AccountError::Query)?;
    Ok(n == 1)
}

pub async fn count(db: &Db) -> Result<i64, AccountError> {
    let c = client(db).await?;
    Ok(c.query_one("SELECT count(*) FROM users", &[])
        .await
        .map_err(|_| AccountError::Query)?
        .get(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_normalised_and_checked() {
        assert_eq!(
            normalise_email("  Field.Officer@Example.IN ").unwrap(),
            "field.officer@example.in"
        );
        assert!(normalise_email("no-at-sign").is_err());
        assert!(normalise_email("a@@b.in").is_err());
        assert!(normalise_email("a@localhost").is_err());
        assert!(normalise_email("bad space@x.in").is_err());
    }

    #[test]
    fn privileged_set_matches_section_4_3() {
        assert!(PRIVILEGED.contains(&Role::Admin));
        assert!(PRIVILEGED.contains(&Role::AlertApprover));
        assert!(!PRIVILEGED.contains(&Role::Viewer));
        assert!(!PRIVILEGED.contains(&Role::Citizen));
    }
}
