//! Minimal PDF writer for the export caveat block (spec 13.2, G12).
//!
//! One font (Helvetica), ASCII text only: other characters become `?`, because the standard
//! font has no Devanagari glyphs and an export must not show blank boxes. Text is written
//! uncompressed, so the banner can be found in the bytes. Pure: builds bytes in memory.

use crate::xlsx_write::WriteError;

const PAGE_W: u32 = 612;
const PAGE_H: u32 = 792;
const MARGIN: u32 = 50;
const LEADING: u32 = 12;
const FONT_SIZE: u32 = 9;
const MAX_CHARS: usize = 100;

/// Replaces anything outside printable ASCII with `?`, then escapes the PDF string delimiters.
fn pdf_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            ' '..='~' => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// Splits a line into pieces of at most `MAX_CHARS` characters. An empty line stays one line.
fn wrap(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars
        .chunks(MAX_CHARS)
        .map(|c| c.iter().collect())
        .collect()
}

/// Lines that fit on one page at the chosen leading.
fn lines_per_page() -> usize {
    ((PAGE_H - 2 * MARGIN) / LEADING) as usize
}

/// A PDF of the given lines, paginated. Returns the file bytes.
pub fn caveat_pdf(lines: &[String]) -> Result<Vec<u8>, WriteError> {
    let text: Vec<String> = lines
        .iter()
        .flat_map(|l| {
            wrap(
                &l.chars()
                    .map(|c| if (' '..='~').contains(&c) { c } else { '?' })
                    .collect::<String>(),
            )
        })
        .collect();
    let per_page = lines_per_page();
    let pages: Vec<&[String]> = if text.is_empty() {
        vec![&text[..0]]
    } else {
        text.chunks(per_page).collect()
    };
    let page_count = pages.len();
    let total_objects = 3 + 2 * page_count;
    // Object numbers: 1 catalog, 2 page tree, 3 font, then (page, content) pairs.
    let mut objects: Vec<String> = Vec::with_capacity(total_objects);
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".to_string());
    let kids: Vec<String> = (0..page_count)
        .map(|k| format!("{} 0 R", 4 + 2 * k))
        .collect();
    objects.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {page_count} >>",
        kids.join(" ")
    ));
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string());
    for (k, page) in pages.iter().enumerate() {
        let content_no = 5 + 2 * k;
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] \
             /Resources << /Font << /F1 3 0 R >> >> /Contents {content_no} 0 R >>"
        ));
        let mut stream = format!(
            "BT /F1 {FONT_SIZE} Tf {LEADING} TL {MARGIN} {} Td",
            PAGE_H - MARGIN - 9
        );
        for (i, line) in page.iter().enumerate() {
            if i > 0 {
                stream.push_str(" T*");
            }
            stream.push_str(&format!(" ({}) Tj", pdf_text(line)));
        }
        stream.push_str(" ET");
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ));
    }

    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::with_capacity(total_objects);
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref_offset = out.len();
    let size = total_objects + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n")
            .as_bytes(),
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("row {i}")).collect()
    }

    #[test]
    fn starts_with_the_pdf_header_and_ends_with_eof() {
        let pdf = caveat_pdf(&lines(2)).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn the_banner_is_written_as_plain_text() {
        let pdf = caveat_pdf(&["SHADOW MODE: not dispatched".to_string()]).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("(SHADOW MODE: not dispatched) Tj"));
    }

    #[test]
    fn every_cross_reference_entry_points_at_its_object() {
        // Work on bytes throughout: the header holds binary bytes, so lossy text would shift offsets.
        let pdf = caveat_pdf(&lines(70)).unwrap();
        let marker = b"startxref\n";
        let at = pdf
            .windows(marker.len())
            .rposition(|w| w == marker)
            .unwrap();
        let tail = String::from_utf8_lossy(&pdf[at + marker.len()..]).to_string();
        let start: usize = tail.lines().next().unwrap().parse().unwrap();
        assert_eq!(&pdf[start..start + 4], b"xref");
        let header = b"xref\n0 ";
        let digits: String = pdf[start + header.len()..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .map(|&b| char::from(b))
            .collect();
        let count: usize = digits.parse().unwrap();
        // Entry 0 (the free entry) starts after the "xref", "0 N" line.
        let entries_start = start + header.len() + digits.len() + 1;
        // 70 lines need two pages: 3 shared objects, 2 per page, and the free entry 0.
        assert_eq!(count, 8);
        for i in 1..count {
            let entry = entries_start + 20 * i;
            let offset: usize = String::from_utf8_lossy(&pdf[entry..entry + 10])
                .parse()
                .unwrap();
            let expected = format!("{i} 0 obj");
            assert_eq!(
                &pdf[offset..offset + expected.len()],
                expected.as_bytes(),
                "object {i}"
            );
        }
    }

    #[test]
    fn long_exports_are_paginated() {
        let pdf = caveat_pdf(&lines(lines_per_page() + 5)).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Count 2 >>"));
    }

    #[test]
    fn long_lines_wrap_and_special_characters_are_escaped() {
        let long = format!("a(b)\\c {}", "x".repeat(150));
        let pieces = wrap(&pdf_text(&long));
        assert!(pieces.iter().all(|p| p.chars().count() <= MAX_CHARS));
        assert!(pdf_text("a(b)\\c").contains("a\\(b\\)\\\\c"));
    }

    #[test]
    fn non_ascii_text_becomes_a_question_mark() {
        let pdf = caveat_pdf(&["report: \u{0939}\u{093f}".to_string()]).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("(report: ??) Tj"));
    }
}
