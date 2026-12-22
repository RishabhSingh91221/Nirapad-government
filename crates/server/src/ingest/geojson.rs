//! GeoJSON ingest for boundary datasets (spec 6.1, vector GIS). Each feature is checked on its
//! own: a feature that fails is rejected with its reasons and never published. The whole file is
//! refused when it is not a FeatureCollection or declares a coordinate system other than WGS 84.

use serde_json::Value;

use super::store::RejectedRow;

/// Dataset code for boundary files.
pub const GEO_DATASET: &str = "geo_boundaries";

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GeoJsonError {
    #[error("not JSON")]
    NotJson,
    #[error("not a FeatureCollection")]
    NotFeatureCollection,
    #[error("unsupported coordinate system")]
    UnsupportedCrs,
    #[error("no features")]
    NoFeatures,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedBoundaries {
    /// Accepted features as staged rows: (feature number, payload). Numbers start at 1.
    pub accepted: Vec<(i32, Value)>,
    pub rejected: Vec<RejectedRow>,
}

/// True when the content (not the file name) is a JSON object, after an optional byte-order mark.
pub fn looks_like_geojson(data: &[u8]) -> bool {
    let body = data.strip_prefix(&UTF8_BOM).unwrap_or(data);
    body.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{')
}

pub fn parse_boundaries(text: &str) -> Result<ParsedBoundaries, GeoJsonError> {
    let root: Value = serde_json::from_str(text).map_err(|_| GeoJsonError::NotJson)?;
    if root.get("type").and_then(Value::as_str) != Some("FeatureCollection") {
        return Err(GeoJsonError::NotFeatureCollection);
    }
    if let Some(crs) = root.get("crs") {
        let name = crs
            .pointer("/properties/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        // RFC 7946 default (no CRS member) is WGS 84; the two spellings below are WGS 84 too.
        let wgs84 = name.is_empty() || name.ends_with("4326") || name.ends_with("CRS84");
        if !wgs84 {
            return Err(GeoJsonError::UnsupportedCrs);
        }
    }
    let features = root
        .get("features")
        .and_then(Value::as_array)
        .ok_or(GeoJsonError::NotFeatureCollection)?;
    if features.is_empty() {
        return Err(GeoJsonError::NoFeatures);
    }
    let mut accepted = Vec::new();
    let mut rejected = Vec::new();
    for (idx, feature) in features.iter().enumerate() {
        let row_no = (idx + 1) as i32;
        match check_feature(feature) {
            Ok(payload) => accepted.push((row_no, payload)),
            Err(reasons) => rejected.push(RejectedRow {
                row_no,
                payload: feature.clone(),
                reasons,
            }),
        }
    }
    Ok(ParsedBoundaries { accepted, rejected })
}

/// Checks one feature. Returns the staged payload, or every reason the feature was refused.
fn check_feature(feature: &Value) -> Result<Value, Vec<String>> {
    let mut reasons = Vec::new();
    let unit_code = feature
        .pointer("/properties/unit_code")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if unit_code.is_none() {
        reasons.push("unit_code:MissingRequired".to_string());
    }
    let geometry = feature.get("geometry").filter(|g| g.is_object());
    let Some(geometry) = geometry else {
        reasons.push("geometry:Missing".to_string());
        return Err(reasons);
    };
    let geometry_type = geometry.get("type").and_then(Value::as_str).unwrap_or("");
    let coords = geometry.get("coordinates");
    let valid = match (geometry_type, coords) {
        ("Point", Some(c)) => position_ok(c),
        ("Polygon", Some(c)) => polygon_ok(c, &mut reasons),
        ("MultiPolygon", Some(c)) => c.as_array().is_some_and(|polys| {
            !polys.is_empty() && polys.iter().all(|p| polygon_ok(p, &mut reasons))
        }),
        _ => {
            reasons.push("geometry:Unsupported".to_string());
            return Err(reasons);
        }
    };
    if !valid && !reasons.iter().any(|r| r.starts_with("geometry:Open")) {
        reasons.push("geometry:InvalidCoordinates".to_string());
    }
    if !reasons.is_empty() {
        return Err(reasons);
    }
    Ok(serde_json::json!({
        "unit_code": unit_code.unwrap_or_default(),
        "geometry_type": geometry_type,
        "geometry": geometry.to_string(),
    }))
}

/// A position is [longitude, latitude] within WGS 84 ranges, with finite numbers.
fn position_ok(v: &Value) -> bool {
    let Some(a) = v.as_array() else { return false };
    if a.len() < 2 {
        return false;
    }
    match (a[0].as_f64(), a[1].as_f64()) {
        (Some(lon), Some(lat)) => {
            lon.is_finite()
                && lat.is_finite()
                && (-180.0..=180.0).contains(&lon)
                && (-90.0..=90.0).contains(&lat)
        }
        _ => false,
    }
}

/// A polygon is one or more rings; each ring has at least four positions and is closed.
fn polygon_ok(v: &Value, reasons: &mut Vec<String>) -> bool {
    let Some(rings) = v.as_array() else {
        return false;
    };
    if rings.is_empty() {
        return false;
    }
    rings.iter().all(|ring| {
        let Some(points) = ring.as_array() else {
            return false;
        };
        if points.len() < 4 || !points.iter().all(position_ok) {
            return false;
        }
        let closed = points.first() == points.last();
        if !closed {
            reasons.push("geometry:OpenRing".to_string());
        }
        closed
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collection(features: &str) -> String {
        format!(r#"{{"type":"FeatureCollection","features":[{features}]}}"#)
    }

    const SQUARE: &str = "[[78.0,25.0],[78.1,25.0],[78.1,25.1],[78.0,25.1],[78.0,25.0]]";

    #[test]
    fn valid_polygon_is_accepted_with_its_geometry() {
        let text = collection(&format!(
            r#"{{"type":"Feature","properties":{{"unit_code":"D001"}},"geometry":{{"type":"Polygon","coordinates":[{SQUARE}]}}}}"#
        ));
        let parsed = parse_boundaries(&text).unwrap();
        assert_eq!(parsed.accepted.len(), 1);
        assert!(parsed.rejected.is_empty());
        assert_eq!(parsed.accepted[0].1["unit_code"], "D001");
        assert_eq!(parsed.accepted[0].1["geometry_type"], "Polygon");
    }

    #[test]
    fn open_ring_is_rejected_with_its_reason() {
        let open = "[[78.0,25.0],[78.1,25.0],[78.1,25.1],[78.0,25.1]]";
        let text = collection(&format!(
            r#"{{"type":"Feature","properties":{{"unit_code":"D001"}},"geometry":{{"type":"Polygon","coordinates":[{open}]}}}}"#
        ));
        let parsed = parse_boundaries(&text).unwrap();
        assert!(parsed.accepted.is_empty());
        assert!(parsed.rejected[0]
            .reasons
            .contains(&"geometry:OpenRing".to_string()));
    }

    #[test]
    fn out_of_range_latitude_and_missing_code_are_rejected() {
        let text = collection(
            r#"{"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[78.0,95.0]}}"#,
        );
        let parsed = parse_boundaries(&text).unwrap();
        let reasons = &parsed.rejected[0].reasons;
        assert!(reasons.contains(&"unit_code:MissingRequired".to_string()));
        assert!(reasons.contains(&"geometry:InvalidCoordinates".to_string()));
    }

    #[test]
    fn unsupported_geometry_type_is_rejected() {
        let text = collection(
            r#"{"type":"Feature","properties":{"unit_code":"D1"},"geometry":{"type":"LineString","coordinates":[[78,25],[79,26]]}}"#,
        );
        let parsed = parse_boundaries(&text).unwrap();
        assert!(parsed.rejected[0]
            .reasons
            .contains(&"geometry:Unsupported".to_string()));
    }

    #[test]
    fn non_wgs84_crs_refuses_the_whole_file() {
        let text = r#"{"type":"FeatureCollection","crs":{"type":"name","properties":{"name":"EPSG:32644"}},"features":[]}"#;
        assert_eq!(
            parse_boundaries(text).unwrap_err(),
            GeoJsonError::UnsupportedCrs
        );
    }

    #[test]
    fn structure_errors_are_refused() {
        assert_eq!(
            parse_boundaries("not json").unwrap_err(),
            GeoJsonError::NotJson
        );
        assert_eq!(
            parse_boundaries(r#"{"type":"Feature"}"#).unwrap_err(),
            GeoJsonError::NotFeatureCollection
        );
        assert_eq!(
            parse_boundaries(r#"{"type":"FeatureCollection","features":[]}"#).unwrap_err(),
            GeoJsonError::NoFeatures
        );
    }

    #[test]
    fn content_decides_the_format_not_the_name() {
        assert!(looks_like_geojson(br#"  {"type":"FeatureCollection"}"#));
        assert!(looks_like_geojson(&[0xEF, 0xBB, 0xBF, b'{']));
        assert!(!looks_like_geojson(b"unit_code,observed_on,level_m\n"));
    }
}
