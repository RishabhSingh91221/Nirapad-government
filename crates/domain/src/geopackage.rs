//! GeoPackage table listing. Reads `sqlite_schema` and then `gpkg_contents` straight from the
//! file's B-tree pages. The reader runs no SQL and writes nothing. Every read is bounded: a page
//! budget, a depth limit and row limits, so a hostile file cannot make it walk the whole file or
//! loop on a cycle of pages.

use crate::formats::{geopackage_header, FormatError};

/// Most pages one file may cause the reader to touch, overflow pages included.
pub const MAX_PAGES_READ: u32 = 4_096;
/// Deepest B-tree the reader follows.
pub const MAX_TREE_DEPTH: u32 = 16;
/// Most `sqlite_schema` rows the reader reads. A file with more is refused.
pub const MAX_SCHEMA_ROWS: usize = 4_096;
/// Most `gpkg_contents` rows returned. Any further rows set `truncated`.
pub const MAX_CONTENTS: usize = 1_024;

/// One row of `gpkg_contents`: a table the GeoPackage says holds data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpkgTable {
    pub table_name: String,
    pub data_type: String,
    pub identifier: Option<String>,
}

/// The listing from `gpkg_contents`, in rowid order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GpkgTables {
    pub tables: Vec<GpkgTable>,
    /// True when the file has more than `MAX_CONTENTS` rows and the rest were not read.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Cell {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob,
}

/// List the tables a GeoPackage declares in `gpkg_contents`. The header is checked first. Returns
/// `NoContents` when the file has no `gpkg_contents` table.
pub fn gpkg_contents(file: &[u8]) -> Result<GpkgTables, FormatError> {
    let header = geopackage_header(file)?;
    let page_size = header.page_size as usize;
    let pages_in_file = u32::try_from(file.len() / page_size).unwrap_or(u32::MAX);
    // A zero page count in the header is allowed for old files; the file length decides then.
    let page_count = if header.page_count == 0 {
        pages_in_file
    } else {
        header.page_count.min(pages_in_file)
    };
    let mut reader = Reader {
        file,
        page_size,
        page_count,
        read: 0,
    };

    let mut schema: Vec<Vec<Cell>> = Vec::new();
    let mut schema_cut = false;
    reader.walk(1, 0, MAX_SCHEMA_ROWS, &mut schema, &mut schema_cut)?;
    if schema_cut {
        return Err(FormatError::TooManyEntries);
    }
    let root = schema
        .iter()
        .find(|row| {
            text_at(row, 0).as_deref() == Some("table")
                && text_at(row, 1).as_deref() == Some("gpkg_contents")
        })
        .and_then(|row| match row.get(3) {
            Some(Cell::Int(page)) => u32::try_from(*page).ok(),
            _ => None,
        })
        .ok_or(FormatError::NoContents)?;

    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let mut truncated = false;
    reader.walk(root, 0, MAX_CONTENTS, &mut rows, &mut truncated)?;
    let tables = rows
        .iter()
        .filter_map(|row| {
            Some(GpkgTable {
                table_name: text_at(row, 0)?,
                data_type: text_at(row, 1)?,
                identifier: text_at(row, 2),
            })
        })
        .collect();
    Ok(GpkgTables { tables, truncated })
}

fn text_at(row: &[Cell], i: usize) -> Option<String> {
    match row.get(i) {
        Some(Cell::Text(s)) => Some(s.clone()),
        _ => None,
    }
}

struct Reader<'a> {
    file: &'a [u8],
    page_size: usize,
    page_count: u32,
    read: u32,
}

impl<'a> Reader<'a> {
    /// Page `number` (1-based), counted against the page budget.
    fn page(&mut self, number: u32) -> Result<&'a [u8], FormatError> {
        if number == 0 || number > self.page_count {
            return Err(FormatError::BadHeader("geopackage"));
        }
        self.read = self.read.checked_add(1).ok_or(FormatError::TooLarge)?;
        if self.read > MAX_PAGES_READ {
            return Err(FormatError::TooLarge);
        }
        let start = (number - 1) as usize * self.page_size;
        slice(self.file, start, self.page_size)
    }

    /// Append the rows of the table B-tree rooted at `number`, in rowid order. Stops and sets
    /// `cut` once `limit` rows are held.
    fn walk(
        &mut self,
        number: u32,
        depth: u32,
        limit: usize,
        out: &mut Vec<Vec<Cell>>,
        cut: &mut bool,
    ) -> Result<(), FormatError> {
        if *cut {
            return Ok(());
        }
        if depth > MAX_TREE_DEPTH {
            return Err(FormatError::TooLarge);
        }
        let page = self.page(number)?;
        let base = if number == 1 { 100 } else { 0 };
        let kind = *slice(page, base, 1)?
            .first()
            .ok_or(FormatError::Truncated)?;
        let cells = be16(page, base + 3)?;
        match kind {
            // Leaf table page: an 8-byte header, then cell pointers.
            0x0d => {
                for i in 0..cells {
                    let mut at = be16(page, base + 8 + 2 * i)?;
                    let total = varint(page, &mut at)? as usize;
                    let _rowid = varint(page, &mut at)?;
                    if out.len() >= limit {
                        *cut = true;
                        return Ok(());
                    }
                    let record = self.payload(page, at, total)?;
                    out.push(record_cells(&record)?);
                }
                Ok(())
            }
            // Interior table page: a 12-byte header, cell pointers, then the rightmost child.
            0x05 => {
                for i in 0..cells {
                    let at = be16(page, base + 12 + 2 * i)?;
                    let child = be32(page, at)?;
                    self.walk(child, depth + 1, limit, out, cut)?;
                    if *cut {
                        return Ok(());
                    }
                }
                let right = be32(page, base + 8)?;
                self.walk(right, depth + 1, limit, out, cut)
            }
            _ => Err(FormatError::BadHeader("geopackage")),
        }
    }

    /// The full record of a table-leaf cell: `total` bytes starting at `local_start`, with any
    /// spill onto overflow pages appended. Layout and limits follow the SQLite file format.
    fn payload(
        &mut self,
        page: &'a [u8],
        local_start: usize,
        total: usize,
    ) -> Result<Vec<u8>, FormatError> {
        let usable = self.page_size;
        let max_local = usable - 35;
        let min_local = (usable - 12) * 32 / 255 - 23;
        if total <= max_local {
            return Ok(slice(page, local_start, total)?.to_vec());
        }
        let k = min_local + (total - min_local) % (usable - 4);
        let local = if k <= max_local { k } else { min_local };
        let mut out = slice(page, local_start, local)?.to_vec();
        let mut next = be32(page, local_start + local)?;
        let mut remaining = total - local;
        while remaining > 0 {
            if next == 0 {
                return Err(FormatError::Truncated);
            }
            let over = self.page(next)?;
            let take = remaining.min(usable - 4);
            out.extend_from_slice(slice(over, 4, take)?);
            remaining -= take;
            next = be32(over, 0)?;
        }
        Ok(out)
    }
}

fn slice(b: &[u8], start: usize, len: usize) -> Result<&[u8], FormatError> {
    let end = start.checked_add(len).ok_or(FormatError::Truncated)?;
    b.get(start..end).ok_or(FormatError::Truncated)
}

fn be16(b: &[u8], at: usize) -> Result<usize, FormatError> {
    let bytes: [u8; 2] = slice(b, at, 2)?
        .try_into()
        .map_err(|_| FormatError::Truncated)?;
    Ok(usize::from(u16::from_be_bytes(bytes)))
}

fn be32(b: &[u8], at: usize) -> Result<u32, FormatError> {
    let bytes: [u8; 4] = slice(b, at, 4)?
        .try_into()
        .map_err(|_| FormatError::Truncated)?;
    Ok(u32::from_be_bytes(bytes))
}

/// SQLite varint: up to nine bytes, big-endian, seven bits each, the ninth byte using all eight.
fn varint(b: &[u8], at: &mut usize) -> Result<u64, FormatError> {
    let mut v: u64 = 0;
    for i in 0..9 {
        let byte = *slice(b, *at, 1)?.first().ok_or(FormatError::Truncated)?;
        *at += 1;
        if i == 8 {
            return Ok((v << 8) | u64::from(byte));
        }
        v = (v << 7) | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(FormatError::Truncated)
}

/// Big-endian two's-complement integer of 1 to 8 bytes.
fn be_signed(bytes: &[u8]) -> i64 {
    let fill = if bytes.first().is_some_and(|b| b & 0x80 != 0) {
        -1
    } else {
        0
    };
    bytes.iter().fold(fill, |acc, &b| (acc << 8) | i64::from(b))
}

/// The column values of one record: a header of serial types, then the values.
fn record_cells(record: &[u8]) -> Result<Vec<Cell>, FormatError> {
    let bad = FormatError::BadHeader("geopackage");
    let mut at = 0usize;
    let header_len = varint(record, &mut at)? as usize;
    if header_len < at || header_len > record.len() {
        return Err(bad);
    }
    let mut serial_types = Vec::new();
    while at < header_len {
        serial_types.push(varint(record, &mut at)?);
    }
    if at != header_len {
        return Err(bad);
    }
    let mut body = header_len;
    let mut cells = Vec::with_capacity(serial_types.len());
    for serial in serial_types {
        let (cell, len) = cell_value(serial, record, body)?;
        cells.push(cell);
        body = body.checked_add(len).ok_or(FormatError::Truncated)?;
    }
    Ok(cells)
}

/// One column value at `at` for serial type `serial`, and the number of bytes it takes.
fn cell_value(serial: u64, record: &[u8], at: usize) -> Result<(Cell, usize), FormatError> {
    Ok(match serial {
        0 => (Cell::Null, 0),
        1..=6 => {
            let len = match serial {
                1 => 1,
                2 => 2,
                3 => 3,
                4 => 4,
                5 => 6,
                _ => 8,
            };
            (Cell::Int(be_signed(slice(record, at, len)?)), len)
        }
        7 => {
            let bytes: [u8; 8] = slice(record, at, 8)?
                .try_into()
                .map_err(|_| FormatError::Truncated)?;
            (Cell::Real(f64::from_be_bytes(bytes)), 8)
        }
        8 => (Cell::Int(0), 0),
        9 => (Cell::Int(1), 0),
        10 | 11 => return Err(FormatError::BadHeader("geopackage")),
        _ => {
            let even = serial % 2 == 0;
            let len = usize::try_from(if even {
                (serial - 12) / 2
            } else {
                (serial - 13) / 2
            })
            .map_err(|_| FormatError::Truncated)?;
            let bytes = slice(record, at, len)?;
            if even {
                (Cell::Blob, len)
            } else {
                (Cell::Text(String::from_utf8_lossy(bytes).into_owned()), len)
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &[u8] = include_bytes!("../tests/fixtures/sample.gpkg");

    #[test]
    fn lists_every_layer_in_gpkg_contents_order() {
        let listing = gpkg_contents(SAMPLE).expect("sample lists");
        assert!(!listing.truncated);
        assert_eq!(listing.tables.len(), 60);
        assert_eq!(listing.tables[0].table_name, "layer_000");
        assert_eq!(listing.tables[0].data_type, "features");
        assert_eq!(listing.tables[0].identifier.as_deref(), Some("Layer 000"));
        assert_eq!(listing.tables[59].table_name, "layer_059");
    }

    #[test]
    fn non_ascii_identifiers_are_kept_as_utf8() {
        let listing = gpkg_contents(SAMPLE).expect("sample lists");
        assert_eq!(listing.tables[59].identifier.as_deref(), Some("नदी स्तर"));
    }

    #[test]
    fn a_row_whose_record_overflows_its_page_is_still_read() {
        // Row 30 has a 2,500-character description, which spills onto overflow pages.
        let listing = gpkg_contents(SAMPLE).expect("sample lists");
        assert_eq!(listing.tables[30].table_name, "layer_030");
        assert_eq!(listing.tables[30].identifier.as_deref(), Some("Layer 030"));
    }

    #[test]
    fn a_file_without_the_geopackage_id_is_refused() {
        let mut plain = SAMPLE.to_vec();
        plain[68..72].copy_from_slice(&0u32.to_be_bytes());
        assert!(matches!(
            gpkg_contents(&plain),
            Err(FormatError::BadHeader("geopackage"))
        ));
    }

    #[test]
    fn truncated_files_fail_without_panicking() {
        // Every cut point must return a value or an error, never a panic or an out-of-range read.
        let mut cut = 100;
        while cut < SAMPLE.len() {
            let _ = gpkg_contents(&SAMPLE[..cut]);
            cut += 211;
        }
        assert!(gpkg_contents(&SAMPLE[..SAMPLE.len() / 2]).is_err());
    }

    #[test]
    fn a_page_cycle_is_stopped_by_the_depth_or_page_budget() {
        // Turn the schema root (page 1) into an interior page whose only child, and rightmost
        // child, is page 1 itself. Without a limit the walk would never end.
        let mut looped = SAMPLE.to_vec();
        looped[100] = 0x05;
        looped[103..105].copy_from_slice(&1u16.to_be_bytes());
        looped[108..112].copy_from_slice(&1u32.to_be_bytes());
        // Cell pointer at offset 112 points to a cell at 200 whose left child is page 1.
        looped[112..114].copy_from_slice(&200u16.to_be_bytes());
        looped[200..204].copy_from_slice(&1u32.to_be_bytes());
        assert_eq!(gpkg_contents(&looped), Err(FormatError::TooLarge));
    }

    #[test]
    fn varint_reads_one_and_two_byte_forms() {
        let mut at = 0;
        assert_eq!(varint(&[0x05], &mut at), Ok(5));
        let mut at = 0;
        assert_eq!(varint(&[0x81, 0x00], &mut at), Ok(128));
        assert_eq!(at, 2);
    }

    #[test]
    fn signed_integers_keep_their_sign() {
        assert_eq!(be_signed(&[0xff]), -1);
        assert_eq!(be_signed(&[0xff, 0xfe]), -2);
        assert_eq!(be_signed(&[0x01, 0x00]), 256);
    }

    #[test]
    fn a_record_decodes_integer_text_and_empty_text() {
        // Header: length 3, serial types 1 (one-byte int) and 13 (zero-length text).
        // Body: the int -1.
        let record = [0x03, 0x01, 0x0d, 0xff];
        assert_eq!(
            record_cells(&record),
            Ok(vec![Cell::Int(-1), Cell::Text(String::new())])
        );
    }

    #[test]
    fn reserved_serial_types_are_refused() {
        let record = [0x02, 0x0a];
        assert!(record_cells(&record).is_err());
    }
}
