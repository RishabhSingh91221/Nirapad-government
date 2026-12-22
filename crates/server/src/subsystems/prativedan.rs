//! PRATIVEDAN — publication and exports with caveat blocks from quality reports.

use nirapad_domain::subsystems::gunavatta::QualityReport;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ExportDocument {
    pub dataset_code: String,
    pub version: i64,
    pub format: String, // csv | geojson
    pub caveat: String,
    pub body: String,
}

pub struct PrativedanService;

impl PrativedanService {
    pub fn export_csv(
        dataset_code: &str,
        version: i64,
        rows: &[Vec<String>],
        quality: Option<&QualityReport>,
    ) -> ExportDocument {
        let caveat = match quality {
            Some(q) if !q.findings.is_empty() => format!(
                "CAVEAT: quality_score={:.2}; findings={}; blocks_publish={}",
                q.score,
                q.findings.len(),
                q.blocks_publish
            ),
            Some(q) => format!("CAVEAT: quality_score={:.2}; no findings", q.score),
            None => "CAVEAT: no quality report attached".into(),
        };
        let mut body = String::new();
        body.push_str(&format!("# {caveat}\n"));
        body.push_str(&format!("# dataset={dataset_code} version={version}\n"));
        for row in rows {
            body.push_str(&row.join(","));
            body.push('\n');
        }
        ExportDocument {
            dataset_code: dataset_code.into(),
            version,
            format: "csv".into(),
            caveat,
            body,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caveat_in_export() {
        let doc = PrativedanService::export_csv(
            "water_level",
            1,
            &[vec!["u1".into(), "1.2".into()]],
            None,
        );
        assert!(doc.body.contains("CAVEAT"));
        assert!(doc.body.contains("water_level"));
    }
}
