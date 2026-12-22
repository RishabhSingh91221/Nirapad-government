//! Configuration drift detection and backup verification. These are checks only: no live
//! backup is taken here, and no restore is performed.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

/// SHA-256 over sorted `name=value` lines. Stable regardless of input order.
pub fn fingerprint(items: &[(&str, &str)]) -> String {
    let sorted: BTreeMap<&str, &str> = items.iter().copied().collect();
    let mut h = Sha256::new();
    for (k, v) in sorted {
        h.update(k.as_bytes());
        h.update(b"=");
        h.update(v.as_bytes());
        h.update(b"\n");
    }
    hex::encode(h.finalize())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftReport {
    /// Names whose current value differs from the recorded fingerprint, or that are new/missing.
    pub drifted: Vec<String>,
}

impl DriftReport {
    pub fn is_clean(&self) -> bool {
        self.drifted.is_empty()
    }
}

/// Compares current named settings with the recorded fingerprints (name -> sha256 of value).
pub fn detect_drift(recorded: &BTreeMap<String, String>, current: &[(&str, &str)]) -> DriftReport {
    let mut drifted = Vec::new();
    let now: BTreeMap<&str, String> = current
        .iter()
        .map(|(k, v)| (*k, hex::encode(Sha256::digest(v.as_bytes()))))
        .collect();
    for (name, digest) in &now {
        match recorded.get(*name) {
            Some(r) if r == digest => {}
            _ => drifted.push((*name).to_string()),
        }
    }
    for name in recorded.keys() {
        if !now.contains_key(name.as_str()) {
            drifted.push(name.clone());
        }
    }
    drifted.sort();
    DriftReport { drifted }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupCheck {
    pub file: String,
    pub expected_sha256: String,
    pub actual_sha256: String,
    pub ok: bool,
}

/// Verifies a backup file against the checksum recorded when it was made.
pub fn verify_backup(path: &Path, expected_sha256: &str) -> std::io::Result<BackupCheck> {
    let bytes = std::fs::read(path)?;
    let actual = hex::encode(Sha256::digest(&bytes));
    Ok(BackupCheck {
        file: path.display().to_string(),
        expected_sha256: expected_sha256.to_ascii_lowercase(),
        ok: actual == expected_sha256.to_ascii_lowercase(),
        actual_sha256: actual,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_ignores_order() {
        let a = fingerprint(&[("a", "1"), ("b", "2")]);
        let b = fingerprint(&[("b", "2"), ("a", "1")]);
        assert_eq!(a, b);
        assert_ne!(a, fingerprint(&[("a", "1"), ("b", "3")]));
    }

    #[test]
    fn drift_detects_changed_new_and_missing() {
        let mut rec = BTreeMap::new();
        rec.insert("db.pool".to_string(), hex::encode(Sha256::digest(b"8")));
        rec.insert("gone".to_string(), hex::encode(Sha256::digest(b"x")));
        let rep = detect_drift(&rec, &[("db.pool", "16"), ("new.key", "y")]);
        assert_eq!(rep.drifted, vec!["db.pool", "gone", "new.key"]);
        let clean = detect_drift(&rec_from(&[("db.pool", "16")]), &[("db.pool", "16")]);
        assert!(clean.is_clean());
    }

    fn rec_from(items: &[(&str, &str)]) -> BTreeMap<String, String> {
        items
            .iter()
            .map(|(k, v)| (k.to_string(), hex::encode(Sha256::digest(v.as_bytes()))))
            .collect()
    }

    #[test]
    fn backup_check_passes_and_fails() {
        let dir = std::env::temp_dir().join(format!("nirapad-backup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("dump.sql");
        std::fs::write(&file, b"backup contents").unwrap();
        let good = hex::encode(Sha256::digest(b"backup contents"));
        assert!(verify_backup(&file, &good).unwrap().ok);
        std::fs::write(&file, b"tampered").unwrap();
        assert!(!verify_backup(&file, &good).unwrap().ok);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
