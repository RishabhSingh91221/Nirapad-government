//! Erasure of personal data (spec section 8, Privacy, and section 11). An administrator records
//! a request. The retention job then removes the user's stored objects and blanks the personal
//! fields in the database, and records completion. Audit events keep their actor identifiers:
//! they are the accountability record and are never rewritten. Consent records are kept as
//! evidence of what was agreed.
//!
//! Order matters. Object deletes run first. If storage is unavailable, the request stays open
//! and is retried, so no personal file is left referenced but unreachable.

use crate::citizen::service::ERASED_RECOMMENDATION_BODY;
use crate::db::Db;
use crate::storage::{ObjectStore, StorageError};

/// The account that scheduled jobs act as. It cannot log in and cannot be erased.
pub const SYSTEM_ACCOUNT_EMAIL: &str = "system@nirapad.invalid";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PrivacyError {
    #[error("unknown user")]
    UnknownUser,
    #[error("protected account")]
    ProtectedAccount,
    #[error("database unavailable")]
    Unavailable,
    #[error("object storage unavailable")]
    Storage,
}

fn query_failed(_: tokio_postgres::Error) -> PrivacyError {
    PrivacyError::Unavailable
}

async fn conn(db: &Db) -> Result<deadpool_postgres::Object, PrivacyError> {
    db.get().await.map_err(|_| PrivacyError::Unavailable)
}

/// Records a request to erase one user, with the administrator who made it. Returns `true` when
/// the request is new and `false` when one is already open or complete.
pub async fn request_erasure(
    db: &Db,
    user_id: i64,
    requested_by: i64,
) -> Result<bool, PrivacyError> {
    let c = conn(db).await?;
    let account = c
        .query_opt("SELECT email FROM users WHERE id = $1", &[&user_id])
        .await
        .map_err(query_failed)?
        .ok_or(PrivacyError::UnknownUser)?;
    if account.get::<_, String>(0) == SYSTEM_ACCOUNT_EMAIL {
        return Err(PrivacyError::ProtectedAccount);
    }
    let inserted = c
        .execute(
            "INSERT INTO erasure_requests (user_id, requested_by)
             VALUES ($1, $2)
             ON CONFLICT (user_id) DO NOTHING",
            &[&user_id, &requested_by],
        )
        .await
        .map_err(query_failed)?;
    Ok(inserted == 1)
}

/// Processes up to `limit` open erasure requests, oldest first. Stops at the first failure so
/// the rest stay open for the next run. Returns how many users were erased.
pub async fn process_erasures(
    db: &Db,
    objects: &dyn ObjectStore,
    limit: i64,
) -> Result<usize, PrivacyError> {
    let pending: Vec<i64> = {
        let c = conn(db).await?;
        c.query(
            "SELECT user_id FROM erasure_requests
              WHERE completed_at IS NULL
              ORDER BY requested_at, user_id
              LIMIT $1",
            &[&limit],
        )
        .await
        .map_err(query_failed)?
        .iter()
        .map(|r| r.get::<_, i64>(0))
        .collect()
    };
    let mut erased = 0usize;
    for user_id in pending {
        erase_user(db, objects, user_id).await?;
        erased += 1;
    }
    Ok(erased)
}

/// Erases one user: stored objects first, then the database in one transaction.
async fn erase_user(db: &Db, objects: &dyn ObjectStore, user_id: i64) -> Result<(), PrivacyError> {
    let keys: Vec<String> = {
        let c = conn(db).await?;
        c.query(
            "SELECT storage_key FROM stored_objects WHERE uploader_id = $1",
            &[&user_id],
        )
        .await
        .map_err(query_failed)?
        .iter()
        .map(|r| r.get::<_, String>(0))
        .collect()
    };
    for key in &keys {
        match objects.delete(key).await {
            Ok(()) | Err(StorageError::NotFound) => {}
            Err(_) => return Err(PrivacyError::Storage),
        }
    }

    let mut c = conn(db).await?;
    let tx = c.transaction().await.map_err(query_failed)?;

    tx.execute(
        "DELETE FROM stored_objects WHERE uploader_id = $1",
        &[&user_id],
    )
    .await
    .map_err(query_failed)?;
    tx.execute("DELETE FROM sessions WHERE user_id = $1", &[&user_id])
        .await
        .map_err(query_failed)?;
    tx.execute("DELETE FROM passkeys WHERE user_id = $1", &[&user_id])
        .await
        .map_err(query_failed)?;
    tx.execute("DELETE FROM totp_secrets WHERE user_id = $1", &[&user_id])
        .await
        .map_err(query_failed)?;
    tx.execute(
        "DELETE FROM totp_used_counters WHERE user_id = $1",
        &[&user_id],
    )
    .await
    .map_err(query_failed)?;
    tx.execute(
        "DELETE FROM webauthn_challenges WHERE user_id = $1",
        &[&user_id],
    )
    .await
    .map_err(query_failed)?;
    tx.execute("DELETE FROM user_roles WHERE user_id = $1", &[&user_id])
        .await
        .map_err(query_failed)?;
    tx.execute(
        "DELETE FROM scope_assignments WHERE user_id = $1",
        &[&user_id],
    )
    .await
    .map_err(query_failed)?;

    // Devices stay: field observations reference them. They are deactivated, not deleted.
    tx.execute(
        "UPDATE mobile_devices SET is_active = false WHERE user_id = $1",
        &[&user_id],
    )
    .await
    .map_err(query_failed)?;

    // Rows that other records reference are kept, with their personal content removed.
    tx.execute(
        "UPDATE field_observations SET payload = '{}'::jsonb WHERE user_id = $1",
        &[&user_id],
    )
    .await
    .map_err(query_failed)?;
    tx.execute(
        "UPDATE recommendations SET body = $2 WHERE user_id = $1",
        &[&user_id, &ERASED_RECOMMENDATION_BODY],
    )
    .await
    .map_err(query_failed)?;

    // The account is blanked and deactivated. The tombstone address is unique per user.
    let tombstone = format!("erased-{user_id}@erased.invalid");
    tx.execute(
        "UPDATE users
            SET email = $2, password_hash = '', display_name = '',
                is_active = false, updated_at = now()
          WHERE id = $1",
        &[&user_id, &tombstone],
    )
    .await
    .map_err(query_failed)?;

    tx.execute(
        "UPDATE erasure_requests SET completed_at = now()
          WHERE user_id = $1 AND completed_at IS NULL",
        &[&user_id],
    )
    .await
    .map_err(query_failed)?;

    tx.commit().await.map_err(query_failed)?;
    Ok(())
}
