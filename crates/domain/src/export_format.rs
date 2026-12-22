//! Export formats with caveats (spec 13.2, G12) and small-cell suppression (spec 11.3).
//!
//! Every export starts with a caveat block that carries classification, report date, geography,
//! reporting period, source versions, methodology, quality and coverage. CSV cells that could be
//! read as formulas are neutralised. GeoJSON is written by hand so the domain crate needs no JSON
//! dependency. Counts below the threshold are suppressed before any export.

/// Caveats printed with every export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caveats {
    pub classification: String,
    pub report_date: String,
    pub geography: String,
    pub reporting_period: String,
    pub source_versions: Vec<String>,
    pub methodology: String,
    pub quality: String,
    pub coverage: String,
}

/// Printed on every export. Hindi (Devanagari) is not embedded in the PDF font, so PDF text outside
/// printable ASCII shows as `?`. XLSX and GeoJSON keep the characters as UTF-8.
pub const TEXT_CAVEAT: &str =
    "text: PDF shows characters outside printable ASCII, Hindi included, as '?'. XLSX and GeoJSON keep them as UTF-8.";

impl Caveats {
    /// The caveat lines, in a fixed order, each without a leading marker.
    pub fn lines(&self) -> Vec<String> {
        vec![
            format!("classification: {}", self.classification),
            format!("report date: {}", self.report_date),
            format!("geography: {}", self.geography),
            format!("reporting period: {}", self.reporting_period),
            format!("source versions: {}", self.source_versions.join("; ")),
            format!("methodology: {}", self.methodology),
            format!("quality: {}", self.quality),
            format!("coverage: {}", self.coverage),
            TEXT_CAVEAT.to_string(),
        ]
    }
}

/// Neutralises a cell that spreadsheets would read as a formula, then applies CSV quoting.
pub fn csv_cell(value: &str) -> String {
    let guarded = match value.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{value}"),
        _ => value.to_string(),
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

/// CSV with the caveat block as `#` comment lines, then the header, then the rows.
pub fn to_csv(caveats: &Caveats, header: &[&str], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    for line in caveats.lines() {
        out.push_str("# ");
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str(
        &header
            .iter()
            .map(|h| csv_cell(h))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push('\n');
    for row in rows {
        out.push_str(
            &row.iter()
                .map(|c| csv_cell(c))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    out
}

/// JSON string literal with escaping for quotes, backslashes and control characters.
pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Whether a classification may leave the server as an export (spec 13.2). Phase 0 exports only
/// public and internal data; restricted and sensitive data never leaves in any format.
pub fn export_allowed(classification: &str) -> bool {
    matches!(classification, "public" | "internal")
}

/// A GeoJSON property value. Counts stay numbers; a suppressed count is `null`, not a string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prop {
    Text(String),
    Count(u64),
    Hidden,
    Flag(bool),
}

/// A feature for GeoJSON output: its properties and a geometry JSON text that the caller has
/// already validated as RFC 7946 (WGS 84, longitude before latitude).
pub struct Feature {
    pub properties: Vec<(String, Prop)>,
    pub geometry_json: String,
}

fn prop_json(p: &Prop) -> String {
    match p {
        Prop::Text(s) => json_string(s),
        Prop::Count(n) => n.to_string(),
        Prop::Hidden => "null".to_string(),
        Prop::Flag(true) => "true".to_string(),
        Prop::Flag(false) => "false".to_string(),
    }
}

/// GeoJSON FeatureCollection (RFC 7946). The caveat lines go in the collection's `properties`, so
/// they travel with the file. The `crs` member is omitted: RFC 7946 removed it, and WGS 84 is the
/// only system.
pub fn to_geojson_lines(caveat_lines: &[String], features: &[Feature]) -> String {
    let caveat_props = caveat_lines
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{}:{}", json_string(&format!("caveat_{i}")), json_string(l)))
        .collect::<Vec<_>>()
        .join(",");
    let items = features
        .iter()
        .map(|f| {
            let props = f
                .properties
                .iter()
                .map(|(k, v)| format!("{}:{}", json_string(k), prop_json(v)))
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "{{\"type\":\"Feature\",\"properties\":{{{props}}},\"geometry\":{}}}",
                f.geometry_json
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"type\":\"FeatureCollection\",\"properties\":{{{caveat_props}}},\"features\":[{items}]}}"
    )
}

/// GeoJSON from a structured caveat block.
pub fn to_geojson(caveats: &Caveats, features: &[Feature]) -> String {
    to_geojson_lines(&caveats.lines(), features)
}

/// Replaces counts below `min` with `None`, so a small cell cannot identify a household. Returns
/// the suppressed cells and how many were suppressed.
pub fn suppress_small_cells(
    counts: &[(String, u64)],
    min: u64,
) -> (Vec<(String, Option<u64>)>, usize) {
    let mut suppressed = 0;
    let out = counts
        .iter()
        .map(|(name, n)| {
            if *n < min {
                suppressed += 1;
                (name.clone(), None)
            } else {
                (name.clone(), Some(*n))
            }
        })
        .collect();
    (out, suppressed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caveats() -> Caveats {
        Caveats {
            classification: "internal".into(),
            report_date: "2026-12-22".into(),
            geography: "district D1".into(),
            reporting_period: "2026-12".into(),
            source_versions: vec!["water_level_readings v3".into()],
            methodology: "composite index v2".into(),
            quality: "all rows validated".into(),
            coverage: "4 of 6 components".into(),
        }
    }

    #[test]
    fn formulas_are_neutralised_in_csv() {
        // A leading formula character gets an apostrophe, and the cell is then quoted.
        assert_eq!(csv_cell("=1+1"), "'=1+1");
        assert_eq!(csv_cell("+SUM(A1)"), "'+SUM(A1)");
        assert_eq!(csv_cell("@cmd"), "'@cmd");
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
    }

    #[test]
    fn csv_has_caveats_then_header_then_rows() {
        let out = to_csv(
            &caveats(),
            &["unit", "score"],
            &[vec!["D1".into(), "0.42".into()]],
        );
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[0].starts_with("# classification: internal"));
        assert_eq!(lines[9], "unit,score");
        assert_eq!(lines[10], "D1,0.42");
    }

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(json_string("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
        assert_eq!(json_string("\u{1}"), "\"\\u0001\"");
    }

    #[test]
    fn geojson_carries_caveats_and_features() {
        let features = vec![Feature {
            properties: vec![("unit_code".into(), Prop::Text("D1".into()))],
            geometry_json: "{\"type\":\"Point\",\"coordinates\":[78.0,25.0]}".into(),
        }];
        let out = to_geojson(&caveats(), &features);
        assert!(out.starts_with("{\"type\":\"FeatureCollection\""));
        assert!(out.contains("\"caveat_0\":\"classification: internal\""));
        assert!(out.contains("\"unit_code\":\"D1\""));
        assert!(!out.contains("crs"), "RFC 7946 has no crs member");
    }

    #[test]
    fn geojson_counts_are_numbers_and_hidden_counts_are_null() {
        let features = vec![
            Feature {
                properties: vec![
                    ("count".into(), Prop::Count(12)),
                    ("suppressed".into(), Prop::Flag(false)),
                ],
                geometry_json: "null".into(),
            },
            Feature {
                properties: vec![
                    ("count".into(), Prop::Hidden),
                    ("suppressed".into(), Prop::Flag(true)),
                ],
                geometry_json: "null".into(),
            },
        ];
        let out = to_geojson_lines(&["coverage: 2 units".to_string()], &features);
        assert!(out.contains("\"count\":12"));
        assert!(out.contains("\"count\":null"));
        assert!(out.contains("\"suppressed\":true"));
        assert!(
            out.contains("\"geometry\":null"),
            "a feature may have no geometry"
        );
    }

    #[test]
    fn only_public_and_internal_classes_are_exported() {
        assert!(export_allowed("public"));
        assert!(export_allowed("internal"));
        assert!(!export_allowed("restricted"));
        assert!(!export_allowed("sensitive"));
        assert!(!export_allowed(""));
    }

    #[test]
    fn small_cells_are_suppressed() {
        let counts = vec![("village A".to_string(), 3), ("village B".to_string(), 12)];
        let (out, n) = suppress_small_cells(&counts, 5);
        assert_eq!(n, 1);
        assert_eq!(out[0].1, None);
        assert_eq!(out[1].1, Some(12));
    }
}

#[cfg(test)]
mod text_caveat_tests {
    use super::*;

    #[test]
    fn every_rendering_states_what_the_pdf_does_with_hindi() {
        let c = Caveats {
            classification: "public".into(),
            report_date: "2026-12-22".into(),
            geography: "test".into(),
            reporting_period: "not stated".into(),
            source_versions: vec!["x v1".into()],
            methodology: "m".into(),
            quality: "q".into(),
            coverage: "c".into(),
        };
        let lines = c.lines();
        assert!(lines.iter().any(|l| l == TEXT_CAVEAT));
        assert!(TEXT_CAVEAT.contains("Hindi"));
        assert!(TEXT_CAVEAT.contains("'?'"));
    }
}
