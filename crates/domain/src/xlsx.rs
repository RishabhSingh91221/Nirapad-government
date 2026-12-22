//! Pure XLSX reading: a bounded XML tokenizer, workbook and relationship readers, shared strings,
//! sheet cells into rows, and RFC 4180 CSV output. The server inflates the ZIP parts; nothing here
//! performs I/O.
//!
//! The tokenizer refuses DOCTYPE and ENTITY declarations, so custom entities (and with them
//! entity-expansion attacks) are never expanded. Only the five predefined entities and numeric
//! character references are decoded.

use thiserror::Error;

pub const MAX_ROWS: usize = 100_000;
pub const MAX_COLUMNS: usize = 512;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum XlsxError {
    #[error("xml is malformed: {0}")]
    Xml(&'static str),
    #[error("xml feature not accepted: {0}")]
    Unsupported(&'static str),
    #[error("cell reference is invalid")]
    BadCellRef,
    #[error("shared string index is out of range")]
    BadSharedString,
    #[error("sheet has more rows than the limit")]
    TooManyRows,
    #[error("sheet has more columns than the limit")]
    TooManyColumns,
    #[error("workbook has no sheets")]
    NoSheets,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok {
    Open {
        name: String,
        attrs: Vec<(String, String)>,
        empty: bool,
    },
    Close(String),
    Text(String),
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn decode(raw: &str) -> Result<String, XlsxError> {
    if !raw.contains('&') {
        return Ok(raw.to_string());
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let semi = after
            .find(';')
            .filter(|&i| i <= 12)
            .ok_or(XlsxError::Xml("unterminated entity"))?;
        let name = &after[..semi];
        let ch = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = if let Some(hex) = name.strip_prefix("#x") {
                    u32::from_str_radix(hex, 16).ok()
                } else if let Some(dec) = name.strip_prefix('#') {
                    dec.parse::<u32>().ok()
                } else {
                    None
                };
                code.and_then(char::from_u32)
                    .ok_or(XlsxError::Unsupported("entity"))?
            }
        };
        out.push(ch);
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Tokenize one XML part. Declarations, processing instructions and comments are skipped.
pub fn tokenize(xml: &[u8]) -> Result<Vec<Tok>, XlsxError> {
    let s = std::str::from_utf8(xml).map_err(|_| XlsxError::Xml("not utf-8"))?;
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        let lt = match rest.find('<') {
            Some(i) => i,
            None => {
                out.push(Tok::Text(decode(rest)?));
                break;
            }
        };
        if lt > 0 {
            out.push(Tok::Text(decode(&rest[..lt])?));
        }
        rest = &rest[lt..];
        if let Some(body) = rest.strip_prefix("<?") {
            let end = body.find("?>").ok_or(XlsxError::Xml("unterminated pi"))?;
            rest = &body[end + 2..];
        } else if let Some(body) = rest.strip_prefix("<!--") {
            let end = body
                .find("-->")
                .ok_or(XlsxError::Xml("unterminated comment"))?;
            rest = &body[end + 3..];
        } else if let Some(body) = rest.strip_prefix("<![CDATA[") {
            let end = body
                .find("]]>")
                .ok_or(XlsxError::Xml("unterminated cdata"))?;
            out.push(Tok::Text(body[..end].to_string()));
            rest = &body[end + 3..];
        } else if rest.starts_with("<!") {
            return Err(XlsxError::Unsupported("doctype or entity declaration"));
        } else if let Some(body) = rest.strip_prefix("</") {
            let end = body.find('>').ok_or(XlsxError::Xml("unterminated close"))?;
            out.push(Tok::Close(local(body[..end].trim()).to_string()));
            rest = &body[end + 1..];
        } else {
            let body = &rest[1..];
            let (tok, consumed) = open_tag(body)?;
            out.push(tok);
            rest = &body[consumed..];
        }
    }
    Ok(out)
}

/// Parse an open tag body (after `<`). Returns the token and the bytes consumed including `>`.
fn open_tag(body: &str) -> Result<(Tok, usize), XlsxError> {
    let bytes = body.as_bytes();
    let name_end = bytes
        .iter()
        .position(|b| b.is_ascii_whitespace() || *b == b'/' || *b == b'>')
        .ok_or(XlsxError::Xml("unterminated tag"))?;
    let name = local(&body[..name_end]).to_string();
    if name.is_empty() {
        return Err(XlsxError::Xml("empty tag name"));
    }
    let mut i = name_end;
    let mut attrs = Vec::new();
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        match bytes.get(i) {
            None => return Err(XlsxError::Xml("unterminated tag")),
            Some(b'>') => {
                return Ok((
                    Tok::Open {
                        name,
                        attrs,
                        empty: false,
                    },
                    i + 1,
                ))
            }
            Some(b'/') => {
                if bytes.get(i + 1) != Some(&b'>') {
                    return Err(XlsxError::Xml("bad self-closing tag"));
                }
                return Ok((
                    Tok::Open {
                        name,
                        attrs,
                        empty: true,
                    },
                    i + 2,
                ));
            }
            Some(_) => {
                let start = i;
                while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                let key = body
                    .get(start..i)
                    .ok_or(XlsxError::Xml("attribute name"))?
                    .to_string();
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if bytes.get(i) != Some(&b'=') {
                    return Err(XlsxError::Xml("attribute without value"));
                }
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                let quote = match bytes.get(i) {
                    Some(q @ (b'"' | b'\'')) => *q,
                    _ => return Err(XlsxError::Xml("attribute value not quoted")),
                };
                i += 1;
                let vstart = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(XlsxError::Xml("unterminated attribute"));
                }
                let raw = body
                    .get(vstart..i)
                    .ok_or(XlsxError::Xml("attribute value"))?;
                attrs.push((key, decode(raw)?));
                i += 1;
            }
        }
    }
}

/// Sheet names and their relationship ids, in workbook order.
pub fn sheet_entries(workbook_xml: &[u8]) -> Result<Vec<(String, String)>, XlsxError> {
    let mut out = Vec::new();
    for t in tokenize(workbook_xml)? {
        if let Tok::Open { name, attrs, .. } = t {
            if name == "sheet" {
                let n = attr(&attrs, "name").unwrap_or_default().to_string();
                let rid = attr(&attrs, "r:id").unwrap_or_default().to_string();
                out.push((n, rid));
            }
        }
    }
    if out.is_empty() {
        return Err(XlsxError::NoSheets);
    }
    Ok(out)
}

/// Relationship id to target path, as written in workbook.xml.rels.
pub fn relationships(rels_xml: &[u8]) -> Result<Vec<(String, String)>, XlsxError> {
    let mut out = Vec::new();
    for t in tokenize(rels_xml)? {
        if let Tok::Open { name, attrs, .. } = t {
            if name == "Relationship" {
                out.push((
                    attr(&attrs, "Id").unwrap_or_default().to_string(),
                    attr(&attrs, "Target").unwrap_or_default().to_string(),
                ));
            }
        }
    }
    Ok(out)
}

/// Shared strings in index order. Phonetic runs (`rPh`) are skipped.
pub fn shared_strings(xml: &[u8]) -> Result<Vec<String>, XlsxError> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let mut in_t = false;
    let mut in_rph = false;
    for t in tokenize(xml)? {
        match t {
            Tok::Open { name, empty, .. } => match name.as_str() {
                "si" => {
                    if empty {
                        out.push(String::new());
                    } else {
                        cur = Some(String::new());
                    }
                }
                "t" => in_t = !empty && !in_rph,
                "rPh" => in_rph = !empty,
                _ => {}
            },
            Tok::Text(s) => {
                if in_t {
                    if let Some(c) = cur.as_mut() {
                        c.push_str(&s);
                    }
                }
            }
            Tok::Close(name) => match name.as_str() {
                "si" => {
                    if let Some(c) = cur.take() {
                        out.push(c);
                    }
                }
                "t" => in_t = false,
                "rPh" => in_rph = false,
                _ => {}
            },
        }
    }
    Ok(out)
}

/// Column index (zero-based) from a cell reference such as `B3`.
pub fn column_index(reference: &str) -> Result<usize, XlsxError> {
    let letters: String = reference
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    if letters.is_empty() || letters.len() > 3 || !letters.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(XlsxError::BadCellRef);
    }
    let mut n: usize = 0;
    for c in letters.chars() {
        n = n * 26 + (usize::from(c as u8 - b'A') + 1);
    }
    let idx = n - 1;
    if idx >= MAX_COLUMNS {
        return Err(XlsxError::TooManyColumns);
    }
    Ok(idx)
}

/// Read a worksheet into rows of cell text. Missing cells are empty strings. Trailing empty rows
/// are dropped. No cell is reinterpreted: numbers stay as written. Use `sheet_rows_styled` to turn
/// date-styled serial numbers into dates.
pub fn sheet_rows(sheet_xml: &[u8], shared: &[String]) -> Result<Vec<Vec<String>>, XlsxError> {
    sheet_rows_styled(sheet_xml, shared, &[])
}

/// As `sheet_rows`. `date_styles[i]` says whether cell style `i` (its index in `cellXfs`) is a date
/// format, as returned by `date_style_flags`. A numeric cell in a date style is written as
/// `YYYY-MM-DD` in the 1900 date system; a value that is not a date serial stays as written.
pub fn sheet_rows_styled(
    sheet_xml: &[u8],
    shared: &[String],
    date_styles: &[bool],
) -> Result<Vec<Vec<String>>, XlsxError> {
    sheet_rows_dated(sheet_xml, shared, date_styles, false)
}

/// As `sheet_rows_styled`, with the workbook's date system: `date1904` is true when the workbook
/// sets `date1904` in `workbookPr`, which makes serial 0 the day 1904-01-01.
pub fn sheet_rows_dated(
    sheet_xml: &[u8],
    shared: &[String],
    date_styles: &[bool],
    date1904: bool,
) -> Result<Vec<Vec<String>>, XlsxError> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Option<Vec<String>> = None;
    // (column, cell type, cell has a date style)
    let mut cell: Option<(usize, String, bool)> = None;
    let mut buf = String::new();
    let mut capturing = false;
    let mut in_rph = false;

    fn finish(
        cur_row: &mut Option<Vec<String>>,
        cell: &mut Option<(usize, String, bool)>,
        buf: &mut String,
        shared: &[String],
        date1904: bool,
    ) -> Result<(), XlsxError> {
        let Some((col, kind, is_date)) = cell.take() else {
            return Ok(());
        };
        let value = match kind.as_str() {
            "s" => {
                let idx: usize = buf.trim().parse().map_err(|_| XlsxError::BadSharedString)?;
                shared.get(idx).cloned().ok_or(XlsxError::BadSharedString)?
            }
            "e" => String::new(),
            "n" if is_date => {
                let iso = if date1904 {
                    serial_text_to_iso_1904(buf)
                } else {
                    serial_text_to_iso(buf)
                };
                iso.unwrap_or_else(|| buf.clone())
            }
            _ => buf.clone(),
        };
        buf.clear();
        let row = cur_row.as_mut().ok_or(XlsxError::Xml("cell outside row"))?;
        if row.len() <= col {
            row.resize(col + 1, String::new());
        }
        row[col] = value;
        Ok(())
    }

    for t in tokenize(sheet_xml)? {
        match t {
            Tok::Open { name, attrs, empty } => match name.as_str() {
                "row" => {
                    if empty {
                        rows.push(Vec::new());
                        if rows.len() > MAX_ROWS {
                            return Err(XlsxError::TooManyRows);
                        }
                    } else {
                        cur_row = Some(Vec::new());
                    }
                }
                "c" => {
                    let col = column_index(attr(&attrs, "r").unwrap_or_default())?;
                    let kind = attr(&attrs, "t").unwrap_or("n").to_string();
                    let is_date = attr(&attrs, "s")
                        .and_then(|s| s.trim().parse::<usize>().ok())
                        .and_then(|i| date_styles.get(i).copied())
                        .unwrap_or(false);
                    cell = Some((col, kind, is_date));
                    buf.clear();
                    if empty {
                        finish(&mut cur_row, &mut cell, &mut buf, shared, date1904)?;
                    }
                }
                "v" | "t" => capturing = cell.is_some() && !empty && !in_rph,
                "rPh" => in_rph = !empty,
                _ => {}
            },
            Tok::Text(s) => {
                if capturing {
                    buf.push_str(&s);
                }
            }
            Tok::Close(name) => match name.as_str() {
                "v" | "t" => capturing = false,
                "rPh" => in_rph = false,
                "c" => finish(&mut cur_row, &mut cell, &mut buf, shared, date1904)?,
                "row" => {
                    if let Some(r) = cur_row.take() {
                        rows.push(r);
                        if rows.len() > MAX_ROWS {
                            return Err(XlsxError::TooManyRows);
                        }
                    }
                }
                _ => {}
            },
        }
    }
    while rows.last().is_some_and(|r| r.iter().all(|c| c.is_empty())) {
        rows.pop();
    }
    Ok(rows)
}

/// Convert an Excel serial number to `YYYY-MM-DD` in the 1900 date system. Serial 1 is 1900-01-01.
/// Serial 60 is the phantom 1900-02-29, which never existed, so it is not converted. Serials from 61
/// count days from 1899-12-30 and serials 1 to 59 from 1899-12-31. The time of day is dropped.
/// Returns None for anything that is not a date serial.
pub fn serial_text_to_iso(text: &str) -> Option<String> {
    let serial: f64 = text.trim().parse().ok()?;
    // 9999-12-31 is serial 2958465.
    if !serial.is_finite() || !(1.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let days = serial.floor() as i64;
    if days == 60 {
        return None;
    }
    let unix_days = if days < 60 {
        days - 25_568
    } else {
        days - 25_569
    };
    let (y, m, d) = civil_from_unix_days(unix_days);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// Convert an Excel serial number to `YYYY-MM-DD` in the 1904 date system, where serial 0 is
/// 1904-01-01 and there is no phantom leap day. The time of day is dropped.
/// Returns None for anything that is not a date serial.
pub fn serial_text_to_iso_1904(text: &str) -> Option<String> {
    let serial: f64 = text.trim().parse().ok()?;
    // 9999-12-31 is serial 2957003 in the 1904 system.
    if !serial.is_finite() || !(0.0..2_957_004.0).contains(&serial) {
        return None;
    }
    // 1904-01-01 is 24107 days before 1970-01-01.
    let unix_days = serial.floor() as i64 - 24_107;
    let (y, m, d) = civil_from_unix_days(unix_days);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// Proleptic Gregorian date from days since 1970-01-01 (Howard Hinnant's civil_from_days).
pub fn civil_from_unix_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m as u32, d as u32)
}

/// Which cell styles are date formats, indexed as in `cellXfs`. Built-in date formats (ids 14 to
/// 22 and 45 to 47) and custom codes with a year or day field count. A workbook without a styles
/// part gives an empty list, so no cell is read as a date.
pub fn date_style_flags(styles_xml: &[u8]) -> Result<Vec<bool>, XlsxError> {
    let mut custom: Vec<(u32, String)> = Vec::new();
    let mut xf_formats: Vec<u32> = Vec::new();
    let mut in_xfs = false;
    for t in tokenize(styles_xml)? {
        match t {
            Tok::Open { name, attrs, .. } => match name.as_str() {
                "numFmt" => {
                    let id = attr(&attrs, "numFmtId").and_then(|v| v.trim().parse::<u32>().ok());
                    if let (Some(id), Some(code)) = (id, attr(&attrs, "formatCode")) {
                        custom.push((id, code.to_string()));
                    }
                }
                "cellXfs" => in_xfs = true,
                "xf" if in_xfs => {
                    let id = attr(&attrs, "numFmtId")
                        .and_then(|v| v.trim().parse::<u32>().ok())
                        .unwrap_or(0);
                    xf_formats.push(id);
                }
                _ => {}
            },
            Tok::Close(name) if name == "cellXfs" => in_xfs = false,
            Tok::Close(_) | Tok::Text(_) => {}
        }
    }
    Ok(xf_formats
        .into_iter()
        .map(|id| is_date_format(id, &custom))
        .collect())
}

fn is_date_format(id: u32, custom: &[(u32, String)]) -> bool {
    if matches!(id, 14..=22 | 45..=47) {
        return true;
    }
    custom
        .iter()
        .find(|(c, _)| *c == id)
        .is_some_and(|(_, code)| date_code(code))
}

/// A custom code is a date when a year or day field appears outside quoted text and brackets.
fn date_code(code: &str) -> bool {
    let mut quoted = false;
    let mut bracketed = false;
    let mut fields = false;
    for ch in code.chars() {
        match ch {
            '"' => quoted = !quoted,
            '[' if !quoted => bracketed = true,
            ']' if !quoted => bracketed = false,
            _ if quoted || bracketed => {}
            'y' | 'Y' | 'd' | 'D' => fields = true,
            _ => {}
        }
    }
    fields
}

/// True when the workbook uses the 1904 date system. Serials are not converted then, because the
/// 1900 rule would give wrong dates.
pub fn uses_1904_date_system(workbook_xml: &[u8]) -> Result<bool, XlsxError> {
    for t in tokenize(workbook_xml)? {
        if let Tok::Open { name, attrs, .. } = t {
            if name == "workbookPr" {
                return Ok(matches!(attr(&attrs, "date1904"), Some("1") | Some("true")));
            }
        }
    }
    Ok(false)
}

/// RFC 4180 CSV: rows are padded to the widest row; fields containing separators, quotes or line
/// breaks are quoted with doubled quotes.
pub fn to_csv(rows: &[Vec<String>]) -> String {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = String::new();
    for row in rows {
        for col in 0..width {
            if col > 0 {
                out.push(',');
            }
            let field = row.get(col).map(String::as_str).unwrap_or("");
            if field.contains([',', '"', '\n', '\r']) {
                out.push('"');
                out.push_str(&field.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(field);
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &[u8] = br#"<?xml version="1.0"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<sheetData>
<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row>
<row r="2"><c r="A2" t="s"><v>3</v></c><c r="B2"><v>1.25</v></c><c r="D2" t="inlineStr"><is><t>x, &quot;y&quot;</t></is></c></row>
<row r="3"/>
</sheetData>
</worksheet>"#;

    const SST: &[u8] = br#"<sst><si><t>unit_code</t></si><si><t>level_m</t></si><si><r><t>obs</t></r><rPh><t>ignored</t></rPh><r><t>_on</t></r></si><si><t>U1 &amp; U2</t></si></sst>"#;

    #[test]
    fn shared_strings_skip_phonetic_runs() {
        let s = shared_strings(SST).expect("sst");
        assert_eq!(s, vec!["unit_code", "level_m", "obs_on", "U1 & U2"]);
    }

    #[test]
    fn sheet_cells_become_rows_with_types_resolved() {
        let shared = shared_strings(SST).expect("sst");
        let rows = sheet_rows(SHEET, &shared).expect("rows");
        assert_eq!(rows.len(), 2, "trailing empty row dropped");
        assert_eq!(rows[0], vec!["unit_code", "level_m", "obs_on"]);
        assert_eq!(rows[1][0], "U1 & U2");
        assert_eq!(rows[1][1], "1.25");
        assert_eq!(rows[1][2], "", "gap filled");
        assert_eq!(rows[1][3], "x, \"y\"");
    }

    #[test]
    fn csv_quotes_fields_that_need_it() {
        let rows = sheet_rows(SHEET, &shared_strings(SST).unwrap_or_default()).unwrap_or_default();
        assert_eq!(
            to_csv(&rows),
            "unit_code,level_m,obs_on,\nU1 & U2,1.25,,\"x, \"\"y\"\"\"\n"
        );
    }

    #[test]
    fn shared_index_out_of_range_is_refused() {
        let bad = br#"<worksheet><sheetData><row><c r="A1" t="s"><v>9</v></c></row></sheetData></worksheet>"#;
        assert_eq!(sheet_rows(bad, &[]), Err(XlsxError::BadSharedString));
    }

    #[test]
    fn doctype_and_entities_are_refused() {
        let bomb = br#"<?xml version="1.0"?><!DOCTYPE x [<!ENTITY a "aaaa">]><sst><si><t>&a;</t></si></sst>"#;
        assert!(matches!(
            shared_strings(bomb),
            Err(XlsxError::Unsupported(_))
        ));
        let unknown = br#"<sst><si><t>&nbsp;</t></si></sst>"#;
        assert!(shared_strings(unknown).is_err());
    }

    #[test]
    fn bad_cell_references_are_refused() {
        assert_eq!(column_index("a1"), Err(XlsxError::BadCellRef));
        assert_eq!(column_index("1"), Err(XlsxError::BadCellRef));
        assert_eq!(column_index("A1"), Ok(0));
        assert_eq!(column_index("AA3"), Ok(26));
        assert_eq!(column_index("ZZZ1"), Err(XlsxError::TooManyColumns));
    }

    #[test]
    fn workbook_and_relationships_are_read() {
        let wb = br#"<workbook><sheets><sheet name="Readings" sheetId="1" r:id="rId1"/><sheet name="Notes" sheetId="2" r:id="rId2"/></sheets></workbook>"#;
        let sheets = sheet_entries(wb).expect("sheets");
        assert_eq!(sheets[0], ("Readings".to_string(), "rId1".to_string()));
        let rels = br#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#;
        assert_eq!(
            relationships(rels).expect("rels")[0],
            ("rId1".to_string(), "worksheets/sheet1.xml".to_string())
        );
        assert_eq!(sheet_entries(b"<workbook/>"), Err(XlsxError::NoSheets));
    }

    #[test]
    fn serial_numbers_convert_in_the_1904_system() {
        assert_eq!(serial_text_to_iso_1904("0").as_deref(), Some("1904-01-01"));
        assert_eq!(serial_text_to_iso_1904("1").as_deref(), Some("1904-01-02"));
        // 1970-01-01 is serial 24107 here and serial 25569 in the 1900 system.
        assert_eq!(
            serial_text_to_iso_1904("24107").as_deref(),
            Some("1970-01-01")
        );
        assert_eq!(
            serial_text_to_iso_1904("45444").as_deref(),
            Some("2028-06-02")
        );
        assert_eq!(
            serial_text_to_iso_1904(" 24107.5 ").as_deref(),
            Some("1970-01-01")
        );
        assert_eq!(serial_text_to_iso_1904("-1"), None);
        assert_eq!(
            serial_text_to_iso_1904("2957003").as_deref(),
            Some("9999-12-31")
        );
        assert_eq!(serial_text_to_iso_1904("2957004"), None);
        assert_eq!(serial_text_to_iso_1904("x"), None);
    }

    #[test]
    fn a_1904_workbook_converts_its_own_serials() {
        // Two cells with the same date: 2024-06-01 is 45444 in 1900 and 43982 in 1904.
        let shared: Vec<String> = Vec::new();
        let sheet = br#"<worksheet><sheetData><row r="1">
            <c r="A1" s="1"><v>43982</v></c>
            <c r="B1" s="0"><v>43982</v></c>
            </row></sheetData></worksheet>"#;
        let rows = sheet_rows_dated(sheet, &shared, &[false, true], true).unwrap();
        assert_eq!(rows[0][0], "2024-06-01");
        assert_eq!(rows[0][1], "43982");
        // The same cells in the 1900 system are read as the 1900 date, not the 1904 one.
        let rows_1900 = sheet_rows_dated(sheet, &shared, &[false, true], false).unwrap();
        assert_eq!(rows_1900[0][0], "2020-05-31");
    }

    #[test]
    fn a_workbook_without_styles_keeps_every_number_as_written() {
        // With no date styles, no cell is a date, whatever its value.
        let shared: Vec<String> = Vec::new();
        let sheet = br#"<worksheet><sheetData><row r="1">
            <c r="A1" s="1"><v>45444</v></c>
            </row></sheetData></worksheet>"#;
        assert_eq!(
            sheet_rows_dated(sheet, &shared, &[], true).unwrap()[0][0],
            "45444"
        );
        assert_eq!(
            sheet_rows_dated(sheet, &shared, &[], false).unwrap()[0][0],
            "45444"
        );
    }

    #[test]
    fn serial_numbers_convert_in_the_1900_system() {
        assert_eq!(serial_text_to_iso("1").as_deref(), Some("1900-01-01"));
        assert_eq!(serial_text_to_iso("59").as_deref(), Some("1900-02-28"));
        // The phantom 1900-02-29 is not a date, so it stays a number.
        assert_eq!(serial_text_to_iso("60"), None);
        assert_eq!(serial_text_to_iso("61").as_deref(), Some("1900-03-01"));
        assert_eq!(serial_text_to_iso("25569").as_deref(), Some("1970-01-01"));
        assert_eq!(serial_text_to_iso("45444").as_deref(), Some("2024-06-01"));
        // The time of day is dropped; the date part is kept.
        assert_eq!(
            serial_text_to_iso(" 45444.75 ").as_deref(),
            Some("2024-06-01")
        );
        // Leap day in 2024 and the last representable serial.
        assert_eq!(serial_text_to_iso("45351").as_deref(), Some("2024-02-29"));
        assert_eq!(serial_text_to_iso("2958465").as_deref(), Some("9999-12-31"));
        assert_eq!(serial_text_to_iso("2958466"), None);
        assert_eq!(serial_text_to_iso("0"), None);
        assert_eq!(serial_text_to_iso("-3"), None);
        assert_eq!(serial_text_to_iso("abc"), None);
        assert_eq!(serial_text_to_iso("NaN"), None);
    }

    #[test]
    fn date_styles_are_read_from_builtin_and_custom_formats() {
        let styles = br#"<styleSheet>
            <numFmts count="2">
              <numFmt numFmtId="164" formatCode="yyyy-mm-dd"/>
              <numFmt numFmtId="165" formatCode="0.00&quot; days&quot;"/>
            </numFmts>
            <cellXfs count="4">
              <xf numFmtId="0"/>
              <xf numFmtId="14"><alignment/></xf>
              <xf numFmtId="164"/>
              <xf numFmtId="165"/>
            </cellXfs>
        </styleSheet>"#;
        assert_eq!(
            date_style_flags(styles).unwrap(),
            vec![false, true, true, false]
        );
    }

    #[test]
    fn date_cells_are_converted_and_other_numbers_are_kept() {
        let shared: Vec<String> = Vec::new();
        let sheet = br#"<worksheet><sheetData>
            <row r="1"><c r="A1"><v>45444</v></c><c r="B1" s="1"><v>45444</v></c><c r="C1" s="1"><v>1.5</v></c></row>
            <row r="2"><c r="A2" s="1" t="inlineStr"><is><t>45444</t></is></c></row>
        </sheetData></worksheet>"#;
        let rows = sheet_rows_styled(sheet, &shared, &[false, true]).unwrap();
        // Column A has no date style, so the serial stays. Column B is a date style and converts.
        // Column C is a date style holding 1.5: the day part is serial 1, which is 1900-01-01.
        assert_eq!(rows[0][0], "45444");
        assert_eq!(rows[0][1], "2024-06-01");
        assert_eq!(rows[0][2], "1900-01-01");
        // Inline text is never reinterpreted, even in a date style.
        assert_eq!(rows[1][0], "45444");
    }

    #[test]
    fn no_styles_means_no_conversion() {
        let shared: Vec<String> = Vec::new();
        let sheet = br#"<worksheet><sheetData><row r="1"><c r="A1" s="1"><v>45444</v></c></row></sheetData></worksheet>"#;
        assert_eq!(sheet_rows(sheet, &shared).unwrap()[0][0], "45444");
        assert_eq!(
            sheet_rows_styled(sheet, &shared, &[]).unwrap()[0][0],
            "45444"
        );
    }

    #[test]
    fn the_1904_date_system_is_detected() {
        let wb_1904 = br#"<workbook><workbookPr date1904="1"/><sheets/></workbook>"#;
        let wb_1900 = br#"<workbook><workbookPr/><sheets/></workbook>"#;
        assert!(uses_1904_date_system(wb_1904).unwrap());
        assert!(!uses_1904_date_system(wb_1900).unwrap());
    }

    #[test]
    fn row_limit_is_enforced() {
        let mut xml = String::from("<worksheet><sheetData>");
        for _ in 0..=MAX_ROWS {
            xml.push_str("<row/>");
        }
        xml.push_str("</sheetData></worksheet>");
        assert_eq!(sheet_rows(xml.as_bytes(), &[]), Err(XlsxError::TooManyRows));
    }
}
