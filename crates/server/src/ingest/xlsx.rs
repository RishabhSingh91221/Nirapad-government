//! XLSX ingest. The first worksheet is inflated with explicit output limits, read by the pure
//! XLSX rules in `nirapad_domain::xlsx`, and returned as CSV so the existing row validation and
//! staging handle it unchanged. Part paths come from the workbook's own relationships and are
//! checked against the archive's directory before anything is read.

use std::io::Read;

use flate2::read::DeflateDecoder;
use nirapad_domain::formats::{self, FormatError, ZipEntry, DEFAULT_ZIP_LIMITS};
use nirapad_domain::xlsx::{self, XlsxError};
use thiserror::Error;

/// Largest inflated part (workbook, relationships, shared strings or one sheet).
pub const MAX_PART_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum XlsxIngestError {
    #[error("archive: {0}")]
    Archive(FormatError),
    #[error("workbook: {0}")]
    Workbook(XlsxError),
    #[error("workbook part is missing: {0}")]
    MissingPart(String),
    #[error("workbook part is too large once inflated")]
    PartTooLarge,
    #[error("workbook part uses an unsupported compression method")]
    UnsupportedMethod,
    #[error("workbook part does not inflate to its declared size")]
    SizeMismatch,
    #[error("workbook part path is not allowed")]
    UnsafePath,
}

fn find<'a>(entries: &'a [ZipEntry], name: &str) -> Option<&'a ZipEntry> {
    entries.iter().find(|e| e.name == name)
}

/// Inflate one part by name. Stored (0) and deflate (8) are the only methods accepted.
fn read_part(data: &[u8], entries: &[ZipEntry], name: &str) -> Result<Vec<u8>, XlsxIngestError> {
    let entry =
        find(entries, name).ok_or_else(|| XlsxIngestError::MissingPart(name.to_string()))?;
    if entry.suspicious_path {
        return Err(XlsxIngestError::UnsafePath);
    }
    if entry.uncompressed > MAX_PART_BYTES {
        return Err(XlsxIngestError::PartTooLarge);
    }
    let raw = formats::zip_entry_bytes(data, entry).map_err(XlsxIngestError::Archive)?;
    let out = match entry.method {
        0 => raw.to_vec(),
        8 => {
            let mut out = Vec::new();
            // Read one byte past the limit so an oversized part is detected, not silently cut.
            DeflateDecoder::new(raw)
                .take(MAX_PART_BYTES + 1)
                .read_to_end(&mut out)
                .map_err(|_| XlsxIngestError::SizeMismatch)?;
            if out.len() as u64 > MAX_PART_BYTES {
                return Err(XlsxIngestError::PartTooLarge);
            }
            out
        }
        _ => return Err(XlsxIngestError::UnsupportedMethod),
    };
    if out.len() as u64 != entry.uncompressed {
        return Err(XlsxIngestError::SizeMismatch);
    }
    Ok(out)
}

/// Target paths are relative to `xl/` unless absolute. Anything that climbs out is refused.
fn resolve_target(target: &str) -> Result<String, XlsxIngestError> {
    let path = match target.strip_prefix('/') {
        Some(abs) => abs.to_string(),
        None => format!("xl/{target}"),
    };
    if path.split('/').any(|p| p == "..") || path.contains('\\') {
        return Err(XlsxIngestError::UnsafePath);
    }
    Ok(path)
}

/// Worksheet names in workbook order.
pub fn sheet_names(data: &[u8]) -> Result<Vec<String>, XlsxIngestError> {
    let entries =
        formats::zip_entries(data, &DEFAULT_ZIP_LIMITS).map_err(XlsxIngestError::Archive)?;
    let wb = read_part(data, &entries, "xl/workbook.xml")?;
    let sheets = xlsx::sheet_entries(&wb).map_err(XlsxIngestError::Workbook)?;
    Ok(sheets.into_iter().map(|(name, _)| name).collect())
}

/// The first worksheet as CSV bytes.
pub fn first_sheet_csv(data: &[u8]) -> Result<Vec<u8>, XlsxIngestError> {
    let entries =
        formats::zip_entries(data, &DEFAULT_ZIP_LIMITS).map_err(XlsxIngestError::Archive)?;
    let wb = read_part(data, &entries, "xl/workbook.xml")?;
    let (_, rid) = xlsx::sheet_entries(&wb)
        .map_err(XlsxIngestError::Workbook)?
        .into_iter()
        .next()
        .ok_or(XlsxIngestError::Workbook(XlsxError::NoSheets))?;
    let rels = read_part(data, &entries, "xl/_rels/workbook.xml.rels")?;
    let target = xlsx::relationships(&rels)
        .map_err(XlsxIngestError::Workbook)?
        .into_iter()
        .find(|(id, _)| *id == rid)
        .map(|(_, t)| t)
        .ok_or_else(|| XlsxIngestError::MissingPart(format!("relationship {rid}")))?;
    let sheet = read_part(data, &entries, &resolve_target(&target)?)?;
    let shared = if find(&entries, "xl/sharedStrings.xml").is_some() {
        let sst = read_part(data, &entries, "xl/sharedStrings.xml")?;
        xlsx::shared_strings(&sst).map_err(XlsxIngestError::Workbook)?
    } else {
        Vec::new()
    };
    // Date cells become YYYY-MM-DD only when the workbook has a styles part that marks them as
    // dates. The serial's epoch follows the workbook's date system (1900 or 1904). Without a
    // styles part no cell is known to be a date, so every number is kept as written.
    let date1904 = xlsx::uses_1904_date_system(&wb).map_err(XlsxIngestError::Workbook)?;
    let date_styles = if find(&entries, "xl/styles.xml").is_some() {
        let styles = read_part(data, &entries, "xl/styles.xml")?;
        xlsx::date_style_flags(&styles).map_err(XlsxIngestError::Workbook)?
    } else {
        Vec::new()
    };
    let rows = xlsx::sheet_rows_dated(&sheet, &shared, &date_styles, date1904)
        .map_err(XlsxIngestError::Workbook)?;
    Ok(xlsx::to_csv(&rows).into_bytes())
}
