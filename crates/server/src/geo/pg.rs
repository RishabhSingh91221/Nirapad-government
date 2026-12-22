//! PostgreSQL geography store (table `geo_units`, migration 0001).
//! Validity dates are carried as days since 1970-01-01, as in the domain model.

use async_trait::async_trait;
use nirapad_domain::scope::{covers as scope_covers, detect_cycle, ParentMap, ScopeError};
use tokio_postgres::error::SqlState;

use super::model::{GeoError, Unit, UnitLevel};
use super::store::GeoStore;
use crate::db::Db;

pub struct PgGeoStore {
    db: Db,
}

impl PgGeoStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, GeoError> {
        self.db.get().await.map_err(|_| GeoError::Unavailable)
    }
}

fn level_str(l: UnitLevel) -> &'static str {
    match l {
        UnitLevel::State => "state",
        UnitLevel::District => "district",
        UnitLevel::Block => "block",
        UnitLevel::Village => "village",
        UnitLevel::Ward => "ward",
    }
}

fn scope_err(e: ScopeError) -> GeoError {
    match e {
        ScopeError::Cycle(_) => GeoError::Cycle,
        ScopeError::DepthExceeded => GeoError::DepthExceeded,
        ScopeError::NotFound(_) => GeoError::NotFound,
    }
}

#[async_trait]
impl GeoStore for PgGeoStore {
    async fn assigned_units(&self, user_id: i64) -> Result<Vec<i64>, GeoError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT unit_id FROM scope_assignments WHERE user_id = $1 ORDER BY unit_id",
                &[&user_id],
            )
            .await
            .map_err(|_| GeoError::Unavailable)?;
        Ok(rows.iter().map(|r| r.get::<_, i64>(0)).collect())
    }

    async fn create_unit(&self, unit: Unit) -> Result<Unit, GeoError> {
        if !unit.has_valid_period() {
            return Err(GeoError::InvalidPeriod);
        }
        let level_name = level_str(unit.level);
        if let Some(parent) = unit.parent_id {
            // The parent must exist and the new unit must not close a cycle.
            let parent_unit = self.get_unit(parent).await?;
            if !unit.period_is_within(&parent_unit) {
                return Err(GeoError::ParentPeriodMismatch);
            }
            let parents = self.parent_map().await?;
            let provisional = parents.keys().copied().max().unwrap_or(0) + 1;
            detect_cycle(provisional, parent, &parents).map_err(scope_err)?;
        }
        let c = self.conn().await?;
        let row = c
            .query_one(
                "INSERT INTO geo_units (code, name_en, name_hi, level, parent_id, valid_from, valid_to)
                 VALUES ($1, $2, $3, $4, $5, DATE '1970-01-01' + $6::int,
                         CASE WHEN $7::int IS NULL THEN NULL ELSE DATE '1970-01-01' + $7::int END)
                 RETURNING id",
                &[
                    &unit.code,
                    &unit.name_en,
                    &unit.name_hi,
                    &level_name,
                    &unit.parent_id,
                    &unit.valid_from,
                    &unit.valid_to,
                ],
            )
            .await
            .map_err(|e| match e.code() {
                Some(code) if *code == SqlState::UNIQUE_VIOLATION => GeoError::DuplicateCode,
                Some(code) if *code == SqlState::FOREIGN_KEY_VIOLATION => GeoError::NotFound,
                _ => GeoError::Unavailable,
            })?;
        Ok(Unit {
            id: row.get(0),
            ..unit
        })
    }

    async fn get_unit(&self, id: i64) -> Result<Unit, GeoError> {
        let c = self.conn().await?;
        let row = c
            .query_opt(
                "SELECT id, code, name_en, name_hi, level, parent_id,
                        (valid_from - DATE '1970-01-01')::int,
                        (valid_to - DATE '1970-01-01')::int
                   FROM geo_units WHERE id = $1",
                &[&id],
            )
            .await
            .map_err(|_| GeoError::Unavailable)?
            .ok_or(GeoError::NotFound)?;
        let level_text: String = row.get(4);
        Ok(Unit {
            id: row.get(0),
            code: row.get(1),
            name_en: row.get(2),
            name_hi: row.get(3),
            level: UnitLevel::parse(&level_text).ok_or(GeoError::InvalidLevel)?,
            parent_id: row.get(5),
            valid_from: row.get(6),
            valid_to: row.get(7),
        })
    }

    async fn parent_map(&self) -> Result<ParentMap, GeoError> {
        let c = self.conn().await?;
        let rows = c
            .query("SELECT id, parent_id FROM geo_units", &[])
            .await
            .map_err(|_| GeoError::Unavailable)?;
        let mut m = ParentMap::new();
        for r in rows {
            m.insert(r.get(0), r.get(1));
        }
        Ok(m)
    }

    async fn covers(&self, scope_unit: i64, target: i64) -> Result<bool, GeoError> {
        let parents = self.parent_map().await?;
        scope_covers(scope_unit, target, &parents).map_err(scope_err)
    }
}
