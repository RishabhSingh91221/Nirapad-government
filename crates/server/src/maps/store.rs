use super::package::{PackageManifest, PackageStatus};
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Mutex;
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct MapPackage {
    pub id: i64,
    pub manifest: PackageManifest,
}

#[derive(Debug, Error, PartialEq)]
pub enum MapStoreError {
    #[error("not found")]
    NotFound,
    #[error("not ready")]
    NotReady,
    #[error("already published")]
    AlreadyPublished,
    #[error("package id already exists")]
    Duplicate,
    #[error("store unavailable")]
    Unavailable,
}

#[async_trait]
pub trait MapStore: Send + Sync {
    async fn create(&self, manifest: PackageManifest) -> Result<MapPackage, MapStoreError>;
    async fn get(&self, id: i64) -> Result<MapPackage, MapStoreError>;
    async fn publish(&self, id: i64) -> Result<MapPackage, MapStoreError>;
}

#[derive(Default)]
pub struct MemoryMapStore {
    inner: Mutex<Mem>,
}

#[derive(Default)]
struct Mem {
    next_id: i64,
    by_id: HashMap<i64, MapPackage>,
}

impl MemoryMapStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl MapStore for MemoryMapStore {
    async fn create(&self, manifest: PackageManifest) -> Result<MapPackage, MapStoreError> {
        let mut m = self.inner.lock().expect("map lock");
        if m.by_id
            .values()
            .any(|p| p.manifest.package_id == manifest.package_id)
        {
            return Err(MapStoreError::Duplicate);
        }
        m.next_id += 1;
        let pkg = MapPackage {
            id: m.next_id,
            manifest,
        };
        m.by_id.insert(pkg.id, pkg.clone());
        Ok(pkg)
    }

    async fn get(&self, id: i64) -> Result<MapPackage, MapStoreError> {
        let m = self.inner.lock().expect("map lock");
        m.by_id.get(&id).cloned().ok_or(MapStoreError::NotFound)
    }

    async fn publish(&self, id: i64) -> Result<MapPackage, MapStoreError> {
        let mut m = self.inner.lock().expect("map lock");
        let pkg = m.by_id.get_mut(&id).ok_or(MapStoreError::NotFound)?;
        if pkg.manifest.status == PackageStatus::Published {
            return Err(MapStoreError::AlreadyPublished);
        }
        if pkg.manifest.status != PackageStatus::Ready {
            return Err(MapStoreError::NotReady);
        }
        pkg.manifest.status = PackageStatus::Published;
        Ok(pkg.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maps::package::{build_package_manifest, LayerProvenance};

    #[tokio::test]
    async fn create_publish() {
        let store = MemoryMapStore::new();
        let layers = vec![LayerProvenance {
            layer_id: "b".into(),
            source_dataset_version: 1,
            data_timestamp_unix: 0,
            crs: "EPSG:4326".into(),
            legend: "x".into(),
            no_data_treatment: "hatched".into(),
        }];
        let manifest =
            build_package_manifest("p1", "D1", layers, "commit", 1000, 3600, true).unwrap();
        let pkg = store.create(manifest).await.unwrap();
        let pubd = store.publish(pkg.id).await.unwrap();
        assert_eq!(pubd.manifest.status, PackageStatus::Published);
    }
}
