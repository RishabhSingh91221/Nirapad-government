//! PostgreSQL map package store (`map_packages`, migration 0012).

use async_trait::async_trait;
use tokio_postgres::error::SqlState;

use super::package::{PackageManifest, PackageStatus};
use super::store::{MapPackage, MapStore, MapStoreError};
use crate::db::Db;

pub struct PgMapStore {
    db: Db,
}

impl PgMapStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, MapStoreError> {
        self.db.get().await.map_err(|_| MapStoreError::Unavailable)
    }
}

fn status_str(s: PackageStatus) -> &'static str {
    match s {
        PackageStatus::Building => "building",
        PackageStatus::Ready => "ready",
        PackageStatus::Published => "published",
        PackageStatus::Expired => "expired",
        PackageStatus::Failed => "failed",
    }
}

fn from_row(r: &tokio_postgres::Row) -> Result<MapPackage, MapStoreError> {
    let mut manifest: PackageManifest =
        serde_json::from_value(r.get("manifest_json")).map_err(|_| MapStoreError::Unavailable)?;
    // The status column is authoritative; the manifest copy is refreshed from it.
    manifest.status = match r.get::<_, &str>("status") {
        "building" => PackageStatus::Building,
        "ready" => PackageStatus::Ready,
        "published" => PackageStatus::Published,
        "expired" => PackageStatus::Expired,
        "failed" => PackageStatus::Failed,
        _ => return Err(MapStoreError::Unavailable),
    };
    Ok(MapPackage {
        id: r.get("id"),
        manifest,
    })
}

#[async_trait]
impl MapStore for PgMapStore {
    async fn create(&self, manifest: PackageManifest) -> Result<MapPackage, MapStoreError> {
        let c = self.conn().await?;
        let json = serde_json::to_value(&manifest).map_err(|_| MapStoreError::Unavailable)?;
        let row = c
            .query_one(
                "INSERT INTO map_packages
                    (package_id, district_code, manifest_json, content_sha256, status, built_at, expires_at)
                 VALUES ($1, $2, $3, $4, $5, to_timestamp($6::float8), to_timestamp($7::float8))
                 RETURNING id",
                &[
                    &manifest.package_id,
                    &manifest.district_code,
                    &json,
                    &manifest.content_sha256,
                    &status_str(manifest.status),
                    &(manifest.built_at_unix as f64),
                    &(manifest.expires_at_unix as f64),
                ],
            )
            .await
            .map_err(|e| match e.code() {
                Some(c) if *c == SqlState::UNIQUE_VIOLATION => MapStoreError::Duplicate,
                _ => MapStoreError::Unavailable,
            })?;
        self.get(row.get(0)).await
    }

    async fn get(&self, id: i64) -> Result<MapPackage, MapStoreError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT id, manifest_json, status FROM map_packages WHERE id = $1",
                &[&id],
            )
            .await
            .map_err(|_| MapStoreError::Unavailable)?
            .ok_or(MapStoreError::NotFound)?;
        from_row(&row)
    }

    async fn publish(&self, id: i64) -> Result<MapPackage, MapStoreError> {
        let mut c = self.conn().await?;
        let tx = c
            .transaction()
            .await
            .map_err(|_| MapStoreError::Unavailable)?;
        let row = tx
            .query_opt(
                "SELECT id, manifest_json, status FROM map_packages WHERE id = $1 FOR UPDATE",
                &[&id],
            )
            .await
            .map_err(|_| MapStoreError::Unavailable)?
            .ok_or(MapStoreError::NotFound)?;
        let current = from_row(&row)?;
        if current.manifest.status == PackageStatus::Published {
            return Err(MapStoreError::AlreadyPublished);
        }
        if current.manifest.status != PackageStatus::Ready {
            return Err(MapStoreError::NotReady);
        }
        tx.execute(
            "UPDATE map_packages SET status = 'published', published_at = now() WHERE id = $1",
            &[&id],
        )
        .await
        .map_err(|_| MapStoreError::Unavailable)?;
        tx.commit().await.map_err(|_| MapStoreError::Unavailable)?;
        self.get(id).await
    }
}
