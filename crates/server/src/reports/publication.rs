//! PRATIVEDAN publication store. A publication is written once and read back by id. The suppression
//! itself is decided by the handler with the pure domain rule; this module keeps the record and
//! attaches each unit's boundary (WGS 84, from PostGIS) so GeoJSON can be written without a second
//! lookup.

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::db::Db;

/// One unit's cell in the published table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationCell {
    pub unit_code: String,
    /// `None` when the count is hidden.
    pub value: Option<u64>,
    /// "primary" or "complementary" when hidden; `None` when shown.
    pub reason: Option<String>,
}

/// Everything the store needs to write one publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPublication {
    pub dataset_code: String,
    pub version_no: i32,
    pub threshold: u32,
    pub classification: String,
    pub coverage_unit_id: Option<i64>,
    pub primary_suppressed: usize,
    pub complementary_suppressed: usize,
    pub caveat_lines: Vec<String>,
    pub cells: Vec<PublicationCell>,
    pub created_by: i64,
}

/// A stored feature: a cell plus its boundary as GeoJSON geometry text, when PostGIS has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredFeature {
    pub unit_code: String,
    pub value: Option<u64>,
    pub reason: Option<String>,
    pub geometry: Option<String>,
}

/// A publication as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPublication {
    pub id: i64,
    pub dataset_code: String,
    pub version_no: i32,
    pub threshold: u32,
    pub classification: String,
    pub coverage_unit_id: Option<i64>,
    pub primary_suppressed: usize,
    pub complementary_suppressed: usize,
    pub caveat_lines: Vec<String>,
    pub features: Vec<StoredFeature>,
    pub created_by: i64,
    /// `None` while the publication is a draft.
    pub published_by: Option<i64>,
}

impl StoredPublication {
    /// "draft" until a second approver publishes it, then "published".
    pub fn status(&self) -> &'static str {
        if self.published_by.is_some() {
            "published"
        } else {
            "draft"
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicationError {
    NotFound,
    Unavailable,
    /// The approver is the creator: the two-person rule refuses it.
    CreatorCannotPublish,
    /// The publication is not a draft (already published).
    NotDraft,
}

#[async_trait]
pub trait PublicationStore: Send + Sync {
    async fn create(&self, new: NewPublication) -> Result<StoredPublication, PublicationError>;
    async fn get(&self, id: i64) -> Result<StoredPublication, PublicationError>;
    /// Records the second approver's publish event. The domain rule runs first; the database
    /// trigger from migration 0030 refuses the same cases again.
    async fn publish(&self, id: i64, approver: i64) -> Result<StoredPublication, PublicationError>;
}

/// PostgreSQL store. Boundaries come from `geo_units.geom` (geometry in WGS 84, longitude first).
pub struct PgPublicationStore {
    db: Db,
}

impl PgPublicationStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

fn feature_json(f: &StoredFeature) -> Value {
    let geometry = f
        .geometry
        .as_deref()
        .and_then(|g| serde_json::from_str::<Value>(g).ok())
        .unwrap_or(Value::Null);
    json!({
        "unit_code": f.unit_code,
        "value": f.value,
        "reason": f.reason,
        "geometry": geometry,
    })
}

fn parse_features(v: &Value) -> Result<Vec<StoredFeature>, PublicationError> {
    let items = v.as_array().ok_or(PublicationError::Unavailable)?;
    items
        .iter()
        .map(|item| {
            let unit_code = item["unit_code"]
                .as_str()
                .ok_or(PublicationError::Unavailable)?
                .to_string();
            let value = match &item["value"] {
                Value::Null => None,
                n => Some(n.as_u64().ok_or(PublicationError::Unavailable)?),
            };
            let reason = match &item["reason"] {
                Value::Null => None,
                r => Some(r.as_str().ok_or(PublicationError::Unavailable)?.to_string()),
            };
            let geometry = match &item["geometry"] {
                Value::Null => None,
                g => Some(g.to_string()),
            };
            Ok(StoredFeature {
                unit_code,
                value,
                reason,
                geometry,
            })
        })
        .collect()
}

#[async_trait]
impl PublicationStore for PgPublicationStore {
    async fn create(&self, new: NewPublication) -> Result<StoredPublication, PublicationError> {
        let c = self
            .db
            .get()
            .await
            .map_err(|_| PublicationError::Unavailable)?;
        let codes: Vec<String> = new
            .cells
            .iter()
            .map(|cell| cell.unit_code.clone())
            .collect();
        let rows = c
            .query(
                "SELECT code, ST_AsGeoJSON(geom, 6) AS geojson
                   FROM geo_units
                  WHERE code = ANY($1) AND geom IS NOT NULL",
                &[&codes],
            )
            .await
            .map_err(|_| PublicationError::Unavailable)?;
        let mut boundaries: HashMap<String, String> = HashMap::new();
        for r in rows {
            let code: String = r.get("code");
            let geojson: String = r.get("geojson");
            boundaries.insert(code, geojson);
        }
        let features: Vec<StoredFeature> = new
            .cells
            .iter()
            .map(|cell| StoredFeature {
                unit_code: cell.unit_code.clone(),
                value: cell.value,
                reason: cell.reason.clone(),
                geometry: boundaries.get(&cell.unit_code).cloned(),
            })
            .collect();
        let feature_values = Value::Array(features.iter().map(feature_json).collect());
        let caveat_values = Value::Array(
            new.caveat_lines
                .iter()
                .map(|l| Value::String(l.clone()))
                .collect(),
        );
        let threshold = i32::try_from(new.threshold).map_err(|_| PublicationError::Unavailable)?;
        let primary =
            i32::try_from(new.primary_suppressed).map_err(|_| PublicationError::Unavailable)?;
        let complementary = i32::try_from(new.complementary_suppressed)
            .map_err(|_| PublicationError::Unavailable)?;
        let row = c
            .query_one(
                "INSERT INTO report_publications
                    (dataset_code, version_no, threshold, classification, coverage_unit_id,
                     primary_suppressed, complementary_suppressed, caveat_lines, features, created_by)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                 RETURNING id",
                &[
                    &new.dataset_code,
                    &new.version_no,
                    &threshold,
                    &new.classification,
                    &new.coverage_unit_id,
                    &primary,
                    &complementary,
                    &caveat_values,
                    &feature_values,
                    &new.created_by,
                ],
            )
            .await
            .map_err(|_| PublicationError::Unavailable)?;
        let id: i64 = row.get("id");
        c.execute(
            "INSERT INTO report_publication_events (publication_id, status, actor_id)
             VALUES ($1, 'draft', $2)",
            &[&id, &new.created_by],
        )
        .await
        .map_err(|_| PublicationError::Unavailable)?;
        Ok(StoredPublication {
            id,
            created_by: new.created_by,
            published_by: None,
            dataset_code: new.dataset_code,
            version_no: new.version_no,
            threshold: new.threshold,
            classification: new.classification,
            coverage_unit_id: new.coverage_unit_id,
            primary_suppressed: new.primary_suppressed,
            complementary_suppressed: new.complementary_suppressed,
            caveat_lines: new.caveat_lines,
            features,
        })
    }

    async fn get(&self, id: i64) -> Result<StoredPublication, PublicationError> {
        let c = self
            .db
            .get()
            .await
            .map_err(|_| PublicationError::Unavailable)?;
        let row = c
            .query_opt(
                "SELECT p.id, p.dataset_code, p.version_no, p.threshold, p.classification,
                        p.coverage_unit_id, p.primary_suppressed, p.complementary_suppressed,
                        p.caveat_lines, p.features, p.created_by,
                        (SELECT e.actor_id FROM report_publication_events e
                          WHERE e.publication_id = p.id AND e.status = 'published') AS published_by
                   FROM report_publications p
                  WHERE p.id = $1",
                &[&id],
            )
            .await
            .map_err(|_| PublicationError::Unavailable)?
            .ok_or(PublicationError::NotFound)?;
        let caveats: Value = row.get("caveat_lines");
        let caveat_lines = caveats
            .as_array()
            .ok_or(PublicationError::Unavailable)?
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .ok_or(PublicationError::Unavailable)
            })
            .collect::<Result<Vec<String>, _>>()?;
        let features_value: Value = row.get("features");
        let threshold: i32 = row.get("threshold");
        let primary: i32 = row.get("primary_suppressed");
        let complementary: i32 = row.get("complementary_suppressed");
        Ok(StoredPublication {
            id: row.get("id"),
            dataset_code: row.get("dataset_code"),
            version_no: row.get("version_no"),
            threshold: u32::try_from(threshold).map_err(|_| PublicationError::Unavailable)?,
            classification: row.get("classification"),
            coverage_unit_id: row.get("coverage_unit_id"),
            primary_suppressed: usize::try_from(primary)
                .map_err(|_| PublicationError::Unavailable)?,
            complementary_suppressed: usize::try_from(complementary)
                .map_err(|_| PublicationError::Unavailable)?,
            caveat_lines,
            features: parse_features(&features_value)?,
            created_by: row.get("created_by"),
            published_by: row.get("published_by"),
        })
    }

    async fn publish(&self, id: i64, approver: i64) -> Result<StoredPublication, PublicationError> {
        let current = self.get(id).await?;
        let status = if current.published_by.is_some() {
            nirapad_domain::publication::PublicationStatus::Published
        } else {
            nirapad_domain::publication::PublicationStatus::Draft
        };
        nirapad_domain::publication::check_publish(current.created_by, approver, status).map_err(
            |e| match e {
                nirapad_domain::publication::PublishRefusal::CreatorCannotPublish => {
                    PublicationError::CreatorCannotPublish
                }
                nirapad_domain::publication::PublishRefusal::NotDraft => PublicationError::NotDraft,
            },
        )?;
        let c = self
            .db
            .get()
            .await
            .map_err(|_| PublicationError::Unavailable)?;
        // A concurrent publish or a creator publish is refused by the database trigger and the
        // unique (publication, status) constraint; both map to a refusal, not a server error.
        c.execute(
            "INSERT INTO report_publication_events (publication_id, status, actor_id)
             VALUES ($1, 'published', $2)",
            &[&id, &approver],
        )
        .await
        .map_err(|e| {
            let text = e
                .as_db_error()
                .map(|d| d.message().to_string())
                .unwrap_or_default();
            if text.contains("two-person rule") {
                PublicationError::CreatorCannotPublish
            } else if text.contains("no draft")
                || e.as_db_error().map(|d| d.code().code()) == Some("23505")
            {
                PublicationError::NotDraft
            } else {
                PublicationError::Unavailable
            }
        })?;
        self.get(id).await
    }
}
