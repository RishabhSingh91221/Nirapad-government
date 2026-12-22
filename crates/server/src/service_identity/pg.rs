//! PostgreSQL persistence for non-human identities.

use super::{validate, ServiceIdentity, ServiceIdentityError};
use crate::db::Db;

pub struct PgServiceIdentityStore {
    db: Db,
}

impl PgServiceIdentityStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn create(
        &self,
        name: &str,
        scope: &str,
        owner_id: i64,
        expires_at: Option<i64>,
    ) -> Result<ServiceIdentity, ServiceIdentityError> {
        validate(name, scope)?;
        if expires_at.is_some_and(|value| value <= 0) {
            return Err(ServiceIdentityError::Invalid);
        }
        let c = self
            .db
            .get()
            .await
            .map_err(|_| ServiceIdentityError::Unavailable)?;
        let row = c
            .query_one(
                "INSERT INTO service_identities (name, scope, expires_at, owner_id)
                 VALUES ($1,$2,$3,$4)
                 RETURNING id, name, scope, expires_at, revoked_at, owner_id",
                &[&name, &scope, &expires_at, &owner_id],
            )
            .await
            .map_err(|_| ServiceIdentityError::Unavailable)?;
        Ok(ServiceIdentity {
            id: row.get(0),
            name: row.get(1),
            scope: row.get(2),
            expires_at: row.get(3),
            revoked_at: row.get(4),
            owner_id: row.get(5),
        })
    }

    pub async fn list(&self) -> Result<Vec<ServiceIdentity>, ServiceIdentityError> {
        let c = self
            .db
            .get()
            .await
            .map_err(|_| ServiceIdentityError::Unavailable)?;
        let rows = c
            .query(
                "SELECT id, name, scope, expires_at, revoked_at, owner_id
                   FROM service_identities
                  ORDER BY id",
                &[],
            )
            .await
            .map_err(|_| ServiceIdentityError::Unavailable)?;
        Ok(rows
            .iter()
            .map(|row| ServiceIdentity {
                id: row.get(0),
                name: row.get(1),
                scope: row.get(2),
                expires_at: row.get(3),
                revoked_at: row.get(4),
                owner_id: row.get(5),
            })
            .collect())
    }

    pub async fn revoke(
        &self,
        id: i64,
        revoked_at: i64,
        credential_sha256: &str,
    ) -> Result<ServiceIdentity, ServiceIdentityError> {
        if revoked_at <= 0
            || credential_sha256.len() != 64
            || !credential_sha256
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return Err(ServiceIdentityError::Invalid);
        }
        let c = self
            .db
            .get()
            .await
            .map_err(|_| ServiceIdentityError::Unavailable)?;
        let row = c
            .query_opt(
                "UPDATE service_identities
                    SET revoked_at = $2, credential_sha256 = $3
                  WHERE id = $1 AND revoked_at IS NULL
                  RETURNING id, name, scope, expires_at, revoked_at, owner_id",
                &[&id, &revoked_at, &credential_sha256],
            )
            .await
            .map_err(|_| ServiceIdentityError::Unavailable)?
            .ok_or(ServiceIdentityError::NotFound)?;
        Ok(ServiceIdentity {
            id: row.get(0),
            name: row.get(1),
            scope: row.get(2),
            expires_at: row.get(3),
            revoked_at: row.get(4),
            owner_id: row.get(5),
        })
    }
}
