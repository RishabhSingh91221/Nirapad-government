//! Versioned CSV export. The header block states classification, version and
//! coverage before the column row. Pure: no I/O, no clock (the caller supplies the day).

pub mod http;
pub mod publication;
pub mod publication_http;

/// Metadata written as `#` comment lines before the header row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportMeta {
    pub dataset_code: String,
    pub version_no: i32,
    pub generated_on_day: i32,
    pub coverage_note: String,
    pub classification: String,
}

/// Quotes a field when it contains a comma, quote, CR or LF; doubles embedded quotes.
pub fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Renders the report. Comment lines carry the metadata; `rows[0]` is the header row.
pub fn render_csv(meta: &ReportMeta, rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# classification: {}\n",
        csv_field(&meta.classification)
    ));
    out.push_str(&format!("# dataset: {}\n", csv_field(&meta.dataset_code)));
    out.push_str(&format!("# version: {}\n", meta.version_no));
    out.push_str(&format!("# generated_on_day: {}\n", meta.generated_on_day));
    out.push_str(&format!("# coverage: {}\n", csv_field(&meta.coverage_note)));
    for row in rows {
        let line: Vec<String> = row.iter().map(|f| csv_field(f)).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> ReportMeta {
        ReportMeta {
            dataset_code: "water_level_readings".into(),
            version_no: 2,
            generated_on_day: 20_000,
            coverage_note: "district A, partial".into(),
            classification: "public".into(),
        }
    }

    #[test]
    fn starts_with_classification_and_version_lines() {
        let out = render_csv(&meta(), &[vec!["unit".into(), "level".into()]]);
        let mut lines = out.lines();
        assert_eq!(lines.next(), Some("# classification: public"));
        assert_eq!(lines.next(), Some("# dataset: water_level_readings"));
        assert_eq!(lines.next(), Some("# version: 2"));
        assert_eq!(lines.next(), Some("# generated_on_day: 20000"));
        assert_eq!(lines.next(), Some("# coverage: \"district A, partial\""));
        assert_eq!(lines.next(), Some("unit,level"));
    }

    #[test]
    fn commas_quotes_and_newlines_are_quoted() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("l1\nl2"), "\"l1\nl2\"");
    }
}
