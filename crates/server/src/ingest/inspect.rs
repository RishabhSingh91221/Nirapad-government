//! File inspection: size, UTF-8, BOM, header, NUL, row limit, SHA-256.

use sha2::{Digest, Sha256};
use thiserror::Error;

const MAX_BYTES: usize = 5 * 1024 * 1024;
const MAX_ROWS: usize = 100_000;

#[derive(Debug, Error, PartialEq)]
pub enum InspectError {
    #[error("file too large")]
    TooLarge,
    #[error("not valid UTF-8")]
    NotUtf8,
    #[error("contains NUL byte")]
    ContainsNul,
    #[error("empty file")]
    Empty,
    #[error("row limit exceeded")]
    RowLimit,
    #[error("missing header")]
    MissingHeader,
}

#[derive(Debug, Clone)]
pub struct InspectReport {
    pub sha256_hex: String,
    pub byte_size: usize,
    pub row_count: usize,
    pub header: Vec<String>,
    pub had_bom: bool,
}

pub fn inspect_bytes(data: &[u8]) -> Result<InspectReport, InspectError> {
    if data.is_empty() {
        return Err(InspectError::Empty);
    }
    if data.len() > MAX_BYTES {
        return Err(InspectError::TooLarge);
    }
    if data.contains(&0) {
        return Err(InspectError::ContainsNul);
    }

    let had_bom = data.starts_with(&[0xEF, 0xBB, 0xBF]);
    let text = if had_bom {
        std::str::from_utf8(&data[3..]).map_err(|_| InspectError::NotUtf8)?
    } else {
        std::str::from_utf8(data).map_err(|_| InspectError::NotUtf8)?
    };

    let mut lines = text.lines();
    let header_line = lines.next().ok_or(InspectError::MissingHeader)?;
    if header_line.trim().is_empty() {
        return Err(InspectError::MissingHeader);
    }
    let header: Vec<String> = header_line
        .split(',')
        .map(|s| s.trim().to_string())
        .collect();

    let mut row_count = 0usize;
    for _ in lines {
        row_count += 1;
        if row_count > MAX_ROWS {
            return Err(InspectError::RowLimit);
        }
    }

    let digest = Sha256::digest(data);
    Ok(InspectReport {
        sha256_hex: hex::encode(digest),
        byte_size: data.len(),
        row_count,
        header,
        had_bom,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vector() {
        let data = b"unit_code,level_m,observed_on\nU1,1.2,2024-06-01\n";
        let r = inspect_bytes(data).unwrap();
        assert_eq!(r.row_count, 1);
        assert_eq!(r.header, vec!["unit_code", "level_m", "observed_on"]);
        assert!(!r.had_bom);
        assert_eq!(r.sha256_hex.len(), 64);
    }

    #[test]
    fn nul_refused() {
        assert_eq!(
            inspect_bytes(b"a\0b").unwrap_err(),
            InspectError::ContainsNul
        );
    }

    #[test]
    fn empty_refused() {
        assert_eq!(inspect_bytes(b"").unwrap_err(), InspectError::Empty);
    }
}
