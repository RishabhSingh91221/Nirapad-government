//! PostgreSQL sync store: `mobile_devices` (migration 0002) and `field_observations`.

use tokio_postgres::error::SqlState;

use super::{
    payload_checksum, validate_batch, validate_platform, DeviceRecord, ItemResult, ItemStatus,
    ObservationIn, SyncError,
};
use crate::db::Db;

pub struct PgSyncStore {
    db: Db,
}

impl PgSyncStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, SyncError> {
        self.db.get().await.map_err(|_| SyncError::Unavailable)
    }

    /// Registers or refreshes a device for the account. Idempotent on (user, device_uuid).
    pub async fn register_device(
        &self,
        user_id: i64,
        device_uuid: &str,
        platform: &str,
        app_version: &str,
    ) -> Result<DeviceRecord, SyncError> {
        validate_platform(platform)?;
        if device_uuid.trim().is_empty() || device_uuid.len() > 128 || app_version.len() > 64 {
            return Err(SyncError::Invalid);
        }
        let c = self.conn().await?;
        let row = c
            .query_one(
                "INSERT INTO mobile_devices (user_id, device_uuid, platform, app_version)
                 VALUES ($1, $2, $3, $4)
                 ON CONFLICT (user_id, device_uuid) DO UPDATE
                    SET app_version = EXCLUDED.app_version, platform = EXCLUDED.platform,
                        is_active = TRUE, revoked_at = NULL
                 RETURNING id, device_uuid, platform, app_version",
                &[&user_id, &device_uuid, &platform, &app_version],
            )
            .await
            .map_err(|_| SyncError::Unavailable)?;
        Ok(DeviceRecord {
            id: row.get(0),
            device_uuid: row.get(1),
            platform: row.get(2),
            app_version: row.get(3),
        })
    }

    /// Platform and app version of the caller's active device, for the minimum-version gate.
    pub async fn device_build(
        &self,
        user_id: i64,
        device_uuid: &str,
    ) -> Result<(String, String), SyncError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT platform, app_version FROM mobile_devices
                  WHERE user_id = $1 AND device_uuid = $2 AND is_active AND revoked_at IS NULL",
                &[&user_id, &device_uuid],
            )
            .await
            .map_err(|_| SyncError::Unavailable)?
            .ok_or(SyncError::UnknownDevice)?;
        Ok((row.get(0), row.get(1)))
    }

    /// Stores a batch in one transaction. Items whose client id already exists for the device
    /// are reported as duplicates and are not stored again. Returns one result per item.
    pub async fn submit_observations(
        &self,
        user_id: i64,
        device_uuid: &str,
        batch: &[ObservationIn],
    ) -> Result<Vec<ItemResult>, SyncError> {
        validate_batch(batch)?;
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(|_| SyncError::Unavailable)?;
        // The device must belong to the session's account and be active.
        let device_id: i64 = tx
            .query_opt(
                "SELECT id FROM mobile_devices
                  WHERE user_id = $1 AND device_uuid = $2 AND is_active AND revoked_at IS NULL",
                &[&user_id, &device_uuid],
            )
            .await
            .map_err(|_| SyncError::Unavailable)?
            .ok_or(SyncError::UnknownDevice)?
            .get(0);

        let mut results = Vec::with_capacity(batch.len());
        for o in batch {
            let checksum = payload_checksum(&o.payload);
            let inserted = tx
                .query_opt(
                    "INSERT INTO field_observations
                        (device_id, user_id, unit_id, client_id, payload, checksum, observed_at)
                     VALUES ($1, $2, $3, $4, $5, $6, to_timestamp($7::float8))
                     ON CONFLICT (device_id, client_id) DO NOTHING
                     RETURNING id",
                    &[
                        &device_id,
                        &user_id,
                        &o.unit_id,
                        &o.client_id,
                        &o.payload,
                        &checksum,
                        &(o.observed_at as f64),
                    ],
                )
                .await
                .map_err(|e| match e.code() {
                    Some(c) if *c == SqlState::FOREIGN_KEY_VIOLATION => SyncError::UnknownUnit,
                    _ => SyncError::Unavailable,
                })?;
            results.push(ItemResult {
                client_id: o.client_id.clone(),
                status: if inserted.is_some() {
                    ItemStatus::Accepted
                } else {
                    ItemStatus::Duplicate
                },
            });
        }
        tx.commit().await.map_err(|_| SyncError::Unavailable)?;
        Ok(results)
    }

    /// Number of stored observations for a device (used by tests and the drift checks).
    pub async fn observation_count(&self, device_id: i64) -> Result<i64, SyncError> {
        let c = self.conn().await?;
        Ok(c.query_one(
            "SELECT COUNT(*) FROM field_observations WHERE device_id = $1",
            &[&device_id],
        )
        .await
        .map_err(|_| SyncError::Unavailable)?
        .get(0))
    }
}
