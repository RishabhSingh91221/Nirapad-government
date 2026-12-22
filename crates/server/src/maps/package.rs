//! Map package manifest: source versions, code commit, checksum, expiry.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageStatus {
    Building,
    Ready,
    Published,
    Expired,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerProvenance {
    pub layer_id: String,
    pub source_dataset_version: i64,
    pub data_timestamp_unix: i64,
    pub crs: String,
    pub legend: String,
    pub no_data_treatment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageManifest {
    pub package_id: String,
    pub district_code: String,
    pub layers: Vec<LayerProvenance>,
    pub code_commit: String,
    pub content_sha256: String,
    pub built_at_unix: i64,
    pub expires_at_unix: i64,
    pub status: PackageStatus,
}

#[derive(Debug, Error, PartialEq)]
pub enum PackageError {
    #[error("no layers")]
    NoLayers,
    #[error("layer not approved")]
    LayerNotApproved,
    #[error("checksum mismatch")]
    ChecksumMismatch,
    #[error("package expired")]
    Expired,
    #[error("not ready")]
    NotReady,
}

/// Build a deterministic content checksum over canonical layer ids + versions + commit.
pub fn content_checksum(
    district_code: &str,
    layers: &[LayerProvenance],
    code_commit: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(district_code.as_bytes());
    hasher.update(b"|");
    hasher.update(code_commit.as_bytes());
    for layer in layers {
        hasher.update(b"|");
        hasher.update(layer.layer_id.as_bytes());
        hasher.update(b":");
        hasher.update(layer.source_dataset_version.to_string().as_bytes());
        hasher.update(b":");
        hasher.update(layer.data_timestamp_unix.to_string().as_bytes());
    }
    hex::encode(hasher.finalize())
}

pub fn build_package_manifest(
    package_id: &str,
    district_code: &str,
    layers: Vec<LayerProvenance>,
    code_commit: &str,
    built_at_unix: i64,
    ttl_secs: i64,
    all_layers_approved: bool,
) -> Result<PackageManifest, PackageError> {
    if layers.is_empty() {
        return Err(PackageError::NoLayers);
    }
    if !all_layers_approved {
        return Err(PackageError::LayerNotApproved);
    }
    let content_sha256 = content_checksum(district_code, &layers, code_commit);
    Ok(PackageManifest {
        package_id: package_id.into(),
        district_code: district_code.into(),
        layers,
        code_commit: code_commit.into(),
        content_sha256,
        built_at_unix,
        expires_at_unix: built_at_unix + ttl_secs,
        status: PackageStatus::Ready,
    })
}

/// Client-side rule: refuse expired packages; never use silently.
pub fn assert_usable(manifest: &PackageManifest, now: i64) -> Result<(), PackageError> {
    if manifest.status != PackageStatus::Published && manifest.status != PackageStatus::Ready {
        return Err(PackageError::NotReady);
    }
    if now >= manifest.expires_at_unix {
        return Err(PackageError::Expired);
    }
    Ok(())
}

/// Verify a claimed checksum matches the manifest content.
pub fn verify_checksum(manifest: &PackageManifest) -> Result<(), PackageError> {
    let computed = content_checksum(
        &manifest.district_code,
        &manifest.layers,
        &manifest.code_commit,
    );
    if computed != manifest.content_sha256 {
        return Err(PackageError::ChecksumMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(id: &str, ver: i64) -> LayerProvenance {
        LayerProvenance {
            layer_id: id.into(),
            source_dataset_version: ver,
            data_timestamp_unix: 1_700_000_000,
            crs: "EPSG:4326".into(),
            legend: "hazard".into(),
            no_data_treatment: "hatched".into(),
        }
    }

    #[test]
    fn build_and_verify() {
        let layers = vec![layer("boundaries", 1), layer("hazard", 2)];
        let m = build_package_manifest(
            "pkg-1",
            "D001",
            layers,
            "abc123",
            1_700_000_000,
            86400,
            true,
        )
        .unwrap();
        assert_eq!(m.status, PackageStatus::Ready);
        assert!(verify_checksum(&m).is_ok());
        assert!(assert_usable(&m, 1_700_000_000).is_ok());
        assert_eq!(
            assert_usable(&m, 1_700_000_000 + 86400).unwrap_err(),
            PackageError::Expired
        );
    }

    #[test]
    fn unapproved_refused() {
        assert_eq!(
            build_package_manifest("p", "D", vec![layer("a", 1)], "c", 0, 1, false).unwrap_err(),
            PackageError::LayerNotApproved
        );
    }

    #[test]
    fn empty_refused() {
        assert_eq!(
            build_package_manifest("p", "D", vec![], "c", 0, 1, true).unwrap_err(),
            PackageError::NoLayers
        );
    }
}
