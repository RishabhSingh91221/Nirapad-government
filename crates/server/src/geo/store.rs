use async_trait::async_trait;

use super::model::{GeoError, Unit};
use nirapad_domain::scope::{covers, detect_cycle, ParentMap};
use std::collections::HashMap;
use std::sync::Mutex;

#[async_trait]
pub trait GeoStore: Send + Sync {
    async fn create_unit(&self, unit: Unit) -> Result<Unit, GeoError>;
    async fn get_unit(&self, id: i64) -> Result<Unit, GeoError>;
    async fn parent_map(&self) -> Result<ParentMap, GeoError>;
    async fn covers(&self, scope_unit: i64, target: i64) -> Result<bool, GeoError>;
    /// Units a user is directly assigned to. Coverage of descendants is checked by `covers`.
    async fn assigned_units(&self, user_id: i64) -> Result<Vec<i64>, GeoError>;
}

#[derive(Default)]
pub struct MemoryGeoStore {
    inner: Mutex<MemoryState>,
}

#[derive(Default)]
struct MemoryState {
    next_id: i64,
    by_id: HashMap<i64, Unit>,
    by_code: HashMap<String, i64>,
    assignments: HashMap<i64, Vec<i64>>,
}

impl MemoryGeoStore {
    /// Assign a user to a unit (test and seed use; production assignments come from the database).
    pub fn assign(&self, user_id: i64, unit_id: i64) {
        self.inner
            .lock()
            .expect("geo lock")
            .assignments
            .entry(user_id)
            .or_default()
            .push(unit_id);
    }
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl GeoStore for MemoryGeoStore {
    async fn assigned_units(&self, user_id: i64) -> Result<Vec<i64>, GeoError> {
        let st = self.inner.lock().expect("geo lock");
        Ok(st.assignments.get(&user_id).cloned().unwrap_or_default())
    }

    async fn create_unit(&self, mut unit: Unit) -> Result<Unit, GeoError> {
        if !unit.has_valid_period() {
            return Err(GeoError::InvalidPeriod);
        }
        let mut st = self.inner.lock().expect("geo lock");
        if st.by_code.contains_key(&unit.code) {
            return Err(GeoError::DuplicateCode);
        }
        // Cycle check if parent set
        if let Some(parent) = unit.parent_id {
            let parent_unit = st.by_id.get(&parent).ok_or(GeoError::NotFound)?;
            if !unit.period_is_within(parent_unit) {
                return Err(GeoError::ParentPeriodMismatch);
            }
            let mut parents = ParentMap::new();
            for (id, u) in &st.by_id {
                parents.insert(*id, u.parent_id);
            }
            // provisional id
            let provisional = st.next_id + 1;
            detect_cycle(provisional, parent, &parents).map_err(|e| match e {
                nirapad_domain::scope::ScopeError::Cycle(_) => GeoError::Cycle,
                nirapad_domain::scope::ScopeError::DepthExceeded => GeoError::DepthExceeded,
                _ => GeoError::Cycle,
            })?;
        }
        st.next_id += 1;
        unit.id = st.next_id;
        st.by_code.insert(unit.code.clone(), unit.id);
        st.by_id.insert(unit.id, unit.clone());
        Ok(unit)
    }

    async fn get_unit(&self, id: i64) -> Result<Unit, GeoError> {
        let st = self.inner.lock().expect("geo lock");
        st.by_id.get(&id).cloned().ok_or(GeoError::NotFound)
    }

    async fn parent_map(&self) -> Result<ParentMap, GeoError> {
        let st = self.inner.lock().expect("geo lock");
        let mut m = ParentMap::new();
        for (id, u) in &st.by_id {
            m.insert(*id, u.parent_id);
        }
        Ok(m)
    }

    async fn covers(&self, scope_unit: i64, target: i64) -> Result<bool, GeoError> {
        let parents = self.parent_map().await?;
        covers(scope_unit, target, &parents).map_err(|e| match e {
            nirapad_domain::scope::ScopeError::Cycle(_) => GeoError::Cycle,
            nirapad_domain::scope::ScopeError::DepthExceeded => GeoError::DepthExceeded,
            nirapad_domain::scope::ScopeError::NotFound(_) => GeoError::NotFound,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::model::UnitLevel;

    fn unit(code: &str, parent: Option<i64>) -> Unit {
        Unit {
            id: 0,
            code: code.into(),
            name_en: code.into(),
            name_hi: "".into(),
            level: UnitLevel::District,
            parent_id: parent,
            valid_from: 0,
            valid_to: None,
        }
    }

    #[tokio::test]
    async fn create_and_cover() {
        let store = MemoryGeoStore::new();
        let root = store.create_unit(unit("S1", None)).await.unwrap();
        let child = store.create_unit(unit("D1", Some(root.id))).await.unwrap();
        assert!(store.covers(root.id, child.id).await.unwrap());
        assert!(!store.covers(child.id, root.id).await.unwrap());
    }

    #[tokio::test]
    async fn duplicate_code() {
        let store = MemoryGeoStore::new();
        store.create_unit(unit("X", None)).await.unwrap();
        assert_eq!(
            store.create_unit(unit("X", None)).await.unwrap_err(),
            GeoError::DuplicateCode
        );
    }
}
