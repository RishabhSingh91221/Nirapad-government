//! Minimal XLSX writer for export caveat blocks (spec 13.2, G12).
//!
//! The package is a ZIP of stored (uncompressed) entries, so the text is readable in the bytes and
//! no compression library is needed. Cells are inline strings, so there is no shared strings part
//! and no styles part. Pure: builds bytes in memory, no I/O.

use std::fmt;

/// Refusals from the writer. Nothing is partially written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteError {
    /// A part, a name or the archive is too large for the classic ZIP fields.
    TooLarge,
    /// The sheet has more columns than this writer supports (A to Z).
    TooManyColumns,
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteError::TooLarge => write!(f, "export is too large for the archive format"),
            WriteError::TooManyColumns => write!(f, "export has more than 26 columns"),
        }
    }
}

/// CRC-32 (IEEE, the ZIP checksum), bit by bit. Exports are small, so a table is not needed.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// A ZIP archive of stored entries. Names are UTF-8 (flag bit 11).
pub fn stored_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, WriteError> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for &(name, data) in entries {
        let offset = u32::try_from(out.len()).map_err(|_| WriteError::TooLarge)?;
        let size = u32::try_from(data.len()).map_err(|_| WriteError::TooLarge)?;
        let name_len = u16::try_from(name.len()).map_err(|_| WriteError::TooLarge)?;
        let crc = crc32(data);
        // Local file header. Date 0x0021 is 1980-01-01, so the time is fixed and reproducible.
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x0021u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        // Central directory header for the same entry.
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0x0021u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).map_err(|_| WriteError::TooLarge)?;
    let cd_size = u32::try_from(central.len()).map_err(|_| WriteError::TooLarge)?;
    let count = u16::try_from(entries.len()).map_err(|_| WriteError::TooLarge)?;
    out.extend_from_slice(&central);
    // End of central directory record (no archive comment).
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// Escapes the five XML special characters. Control characters are dropped: XML 1.0 forbids them.
pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn column_letter(index: usize) -> Result<char, WriteError> {
    if index < 26 {
        // 0 to 25 always fits in one byte of 'A'..'Z'.
        Ok(char::from(
            b'A' + u8::try_from(index).map_err(|_| WriteError::TooManyColumns)?,
        ))
    } else {
        Err(WriteError::TooManyColumns)
    }
}

/// The worksheet XML: one row per entry, one inline string per cell.
pub fn sheet_xml(rows: &[Vec<String>]) -> Result<String, WriteError> {
    let mut body = String::new();
    for (r, row) in rows.iter().enumerate() {
        let row_no = r + 1;
        body.push_str(&format!("<row r=\"{row_no}\">"));
        for (c, value) in row.iter().enumerate() {
            let reference = format!("{}{row_no}", column_letter(c)?);
            body.push_str(&format!(
                "<c r=\"{reference}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                xml_escape(value)
            ));
        }
        body.push_str("</row>");
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <sheetData>{body}</sheetData></worksheet>"
    ))
}

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
</Types>";

const ROOT_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>";

const WORKBOOK: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheets><sheet name=\"Export\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";

const WORKBOOK_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
</Relationships>";

/// A one-sheet workbook. The first rows are the banner and the caveat lines; then the header row
/// and the data rows. Every value is stored as text, so a formula cannot run from an export.
pub fn caveat_xlsx(
    banner: &str,
    caveat_lines: &[String],
    header: &[&str],
    rows: &[Vec<String>],
) -> Result<Vec<u8>, WriteError> {
    let mut grid: Vec<Vec<String>> = Vec::new();
    grid.push(vec![banner.to_string()]);
    for line in caveat_lines {
        grid.push(vec![line.clone()]);
    }
    grid.push(Vec::new());
    grid.push(header.iter().map(|h| h.to_string()).collect());
    grid.extend(rows.iter().cloned());
    let sheet = sheet_xml(&grid)?;
    stored_zip(&[
        ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
        ("_rels/.rels", ROOT_RELS.as_bytes()),
        ("xl/workbook.xml", WORKBOOK.as_bytes()),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_RELS.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the central directory back: (name, crc, data) for every entry.
    fn read_back(zip: &[u8]) -> Vec<(String, u32, Vec<u8>)> {
        let eocd = zip.len() - 22;
        assert_eq!(&zip[eocd..eocd + 4], &0x0605_4b50u32.to_le_bytes());
        let count = u16::from_le_bytes([zip[eocd + 10], zip[eocd + 11]]) as usize;
        let mut at = u32::from_le_bytes(zip[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
        let mut out = Vec::new();
        for _ in 0..count {
            assert_eq!(&zip[at..at + 4], &0x0201_4b50u32.to_le_bytes());
            let crc = u32::from_le_bytes(zip[at + 16..at + 20].try_into().unwrap());
            let nlen = u16::from_le_bytes([zip[at + 28], zip[at + 29]]) as usize;
            let offset = u32::from_le_bytes(zip[at + 42..at + 46].try_into().unwrap()) as usize;
            let name = String::from_utf8(zip[at + 46..at + 46 + nlen].to_vec()).unwrap();
            // Local header: name length at 26, extra length at 28, data after both.
            let lnlen = u16::from_le_bytes([zip[offset + 26], zip[offset + 27]]) as usize;
            let lxlen = u16::from_le_bytes([zip[offset + 28], zip[offset + 29]]) as usize;
            let size = u32::from_le_bytes(zip[at + 24..at + 28].try_into().unwrap()) as usize;
            let start = offset + 30 + lnlen + lxlen;
            out.push((name, crc, zip[start..start + size].to_vec()));
            at += 46 + nlen;
        }
        out
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn stored_entries_round_trip_with_valid_checksums() {
        let zip = stored_zip(&[("a.txt", b"hello"), ("dir/b.xml", b"<x/>")]).unwrap();
        let entries = read_back(&zip);
        assert_eq!(entries.len(), 2);
        for (name, crc, data) in &entries {
            assert_eq!(crc32(data), *crc, "checksum of {name}");
        }
        assert_eq!(entries[0].0, "a.txt");
        assert_eq!(entries[0].2, b"hello");
        assert_eq!(entries[1].2, b"<x/>");
    }

    #[test]
    fn xlsx_carries_banner_caveats_and_escaped_cells() {
        let bytes = caveat_xlsx(
            "SHADOW MODE: not dispatched",
            &["classification: internal".to_string()],
            &["unit_code", "count"],
            &[vec!["D&1".into(), "12".into()]],
        )
        .unwrap();
        let entries = read_back(&bytes);
        let names: Vec<&str> = entries.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "[Content_Types].xml",
                "_rels/.rels",
                "xl/workbook.xml",
                "xl/_rels/workbook.xml.rels",
                "xl/worksheets/sheet1.xml",
            ]
        );
        let sheet = String::from_utf8(entries[4].2.clone()).unwrap();
        assert!(sheet.contains("SHADOW MODE: not dispatched"));
        assert!(sheet.contains("classification: internal"));
        assert!(sheet.contains("D&amp;1"), "ampersands are escaped");
        assert!(
            sheet.contains("<c r=\"A4\" t=\"inlineStr\"><is><t xml:space=\"preserve\">unit_code"),
            "the header is the fourth row: {sheet}"
        );
    }

    #[test]
    fn hindi_text_is_kept_as_utf8_in_the_sheet() {
        let hindi = "\u{0939}\u{093f}\u{0928}\u{094d}\u{0926}\u{0940}";
        let xml = sheet_xml(&[vec![hindi.to_string(), "1".to_string()]]).unwrap();
        assert!(
            xml.contains(hindi),
            "the Devanagari characters reach the sheet unchanged"
        );
        assert!(!xml.contains("??"));
    }

    #[test]
    fn xml_drops_control_characters_and_escapes_markup() {
        assert_eq!(xml_escape("a<b>&\"'\u{1}c"), "a&lt;b&gt;&amp;&quot;&apos;c");
    }

    #[test]
    fn too_many_columns_is_refused() {
        let header: Vec<&str> = vec!["x"; 27];
        assert_eq!(
            caveat_xlsx("b", &[], &header, &[]),
            Err(WriteError::TooManyColumns)
        );
    }
}
