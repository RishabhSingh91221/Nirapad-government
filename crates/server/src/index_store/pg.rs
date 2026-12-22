//! PostgreSQL index store (`index_versions`, migration 0001).

use async_trait::async_trait;
use nirapad_domain::index::{Component, WeightSet};
use serde_json::{json, Value};

use super::service::{
    component_from_key, component_key, IndexServiceError, IndexStore, IndexVersion, VersionStatus,
};
use crate::db::Db;

/// Advisory lock key serialising version-number allocation.
const VERSION_LOCK: i64 = 727_275;

pub struct PgIndexStore {
    db: Db,
}

impl PgIndexStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, IndexServiceError> {
        self.db
            .get()
            .await
            .map_err(|_| IndexServiceError::Unavailable)
    }
}

fn weights_to_json(w: &WeightSet) -> Value {
    let mut m = serde_json::Map::new();
    for (c, v) in w.weights.iter() {
        m.insert(component_key(*c).to_string(), json!(v));
    }
    Value::Object(m)
}

fn weights_from_json(v: &Value, version: i64) -> Result<WeightSet, IndexServiceError> {
    let obj = v.as_object().ok_or(IndexServiceError::Unavailable)?;
    let mut arr: Vec<(Component, f64)> = Vec::with_capacity(6);
    for c in Component::ALL {
        let w = obj
            .get(component_key(c))
            .and_then(Value::as_f64)
            .ok_or(IndexServiceError::Unavailable)?;
        arr.push((c, w));
    }
    let _ = component_from_key; // keys are fixed; parsing kept for symmetry in audits
    Ok(WeightSet {
        version,
        weights: arr.try_into().map_err(|_| IndexServiceError::Unavailable)?,
    })
}

fn status_str(s: VersionStatus) -> &'static str {
    match s {
        VersionStatus::Proposed => "proposed",
        VersionStatus::Approved => "approved",
        VersionStatus::Superseded => "superseded",
    }
}

fn parse_status(s: &str) -> Result<VersionStatus, IndexServiceError> {
    match s {
        "proposed" => Ok(VersionStatus::Proposed),
        "approved" => Ok(VersionStatus::Approved),
        "superseded" => Ok(VersionStatus::Superseded),
        _ => Err(IndexServiceError::Unavailable),
    }
}

fn from_row(r: &tokio_postgres::Row) -> Result<IndexVersion, IndexServiceError> {
    let version: i64 = r.get("version");
    Ok(IndexVersion {
        version,
        weights: weights_from_json(&r.get::<_, Value>("weights_json"), version)?,
        status: parse_status(r.get::<_, &str>("status"))?,
        proposed_by: r.get::<_, Option<i64>>("proposed_by").unwrap_or(0),
        approved_by: r.get("approved_by"),
    })
}

const COLS: &str = "version, weights_json, status, proposed_by, approved_by";

#[async_trait]
impl IndexStore for PgIndexStore {
    async fn create_version(
        &self,
        weights: WeightSet,
        proposed_by: i64,
    ) -> Result<IndexVersion, IndexServiceError> {
        weights
            .validate()
            .map_err(|e| IndexServiceError::Compute(e.to_string()))?;
        let mut c = self.conn().await?;
        let tx = c
            .transaction()
            .await
            .map_err(|_| IndexServiceError::Unavailable)?;
        tx.execute("SELECT pg_advisory_xact_lock($1)", &[&VERSION_LOCK])
            .await
            .map_err(|_| IndexServiceError::Unavailable)?;
        let next: i64 = tx
            .query_one(
                "SELECT COALESCE(MAX(version), 0) + 1 FROM index_versions",
                &[],
            )
            .await
            .map_err(|_| IndexServiceError::Unavailable)?
            .get(0);
        tx.execute(
            "INSERT INTO index_versions (version, weights_json, status, proposed_by)
             VALUES ($1, $2, 'proposed', $3)",
            &[&next, &weights_to_json(&weights), &proposed_by],
        )
        .await
        .map_err(|e| match e.code() {
            Some(c) if *c == tokio_postgres::error::SqlState::FOREIGN_KEY_VIOLATION => {
                IndexServiceError::NotFound
            }
            _ => IndexServiceError::Unavailable,
        })?;
        tx.commit()
            .await
            .map_err(|_| IndexServiceError::Unavailable)?;
        self.get(next).await
    }

    async fn approve_version(
        &self,
        version: i64,
        approver_id: i64,
    ) -> Result<IndexVersion, IndexServiceError> {
        let mut c = self.conn().await?;
        let tx = c
            .transaction()
            .await
            .map_err(|_| IndexServiceError::Unavailable)?;
        let row = tx
            .query_opt(
                &format!("SELECT {COLS} FROM index_versions WHERE version = $1 FOR UPDATE"),
                &[&version],
            )
            .await
            .map_err(|_| IndexServiceError::Unavailable)?
            .ok_or(IndexServiceError::NotFound)?;
        let entry = from_row(&row)?;
        if entry.status != VersionStatus::Proposed {
            return Err(IndexServiceError::NotProposed);
        }
        if entry.proposed_by == approver_id {
            return Err(IndexServiceError::ProposerExcluded);
        }
        tx.execute(
            "UPDATE index_versions SET status = 'superseded' WHERE status = 'approved'",
            &[],
        )
        .await
        .map_err(|_| IndexServiceError::Unavailable)?;
        tx.execute(
            "UPDATE index_versions SET status = $2, approved_by = $3, approved_at = now() WHERE version = $1",
            &[&version, &status_str(VersionStatus::Approved), &approver_id],
        )
        .await
        .map_err(|_| IndexServiceError::Unavailable)?;
        tx.commit()
            .await
            .map_err(|_| IndexServiceError::Unavailable)?;
        self.get(version).await
    }

    async fn latest_approved(&self) -> Result<Option<IndexVersion>, IndexServiceError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!("SELECT {COLS} FROM index_versions WHERE status = 'approved' ORDER BY version DESC LIMIT 1"),
                &[],
            )
            .await
            .map_err(|_| IndexServiceError::Unavailable)?;
        row.as_ref().map(from_row).transpose()
    }
}

impl PgIndexStore {
    async fn get(&self, version: i64) -> Result<IndexVersion, IndexServiceError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                &format!("SELECT {COLS} FROM index_versions WHERE version = $1"),
                &[&version],
            )
            .await
            .map_err(|_| IndexServiceError::Unavailable)?
            .ok_or(IndexServiceError::NotFound)?;
        from_row(&row)
    }
}
