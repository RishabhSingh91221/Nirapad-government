//! Geographic scope guard. A user may act on a unit only when one of their assigned units is
//! that unit or an ancestor of it. Fails closed: any store error refuses access.

use super::store::GeoStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeGuardError {
    Outside,
    Unavailable,
}

pub async fn ensure_in_scope(
    store: &dyn GeoStore,
    user_id: i64,
    unit_id: i64,
) -> Result<(), ScopeGuardError> {
    let assigned = store
        .assigned_units(user_id)
        .await
        .map_err(|_| ScopeGuardError::Unavailable)?;
    for scope_unit in assigned {
        let covered = store
            .covers(scope_unit, unit_id)
            .await
            .map_err(|_| ScopeGuardError::Unavailable)?;
        if covered {
            return Ok(());
        }
    }
    Err(ScopeGuardError::Outside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::model::{Unit, UnitLevel};
    use crate::geo::store::MemoryGeoStore;

    fn unit(code: &str, level: UnitLevel, parent_id: Option<i64>) -> Unit {
        Unit {
            id: 0,
            code: code.into(),
            name_en: code.into(),
            name_hi: String::new(),
            level,
            parent_id,
            valid_from: 0,
            valid_to: None,
        }
    }

    #[tokio::test]
    async fn child_of_assigned_unit_is_allowed_and_other_district_refused() {
        let store = MemoryGeoStore::new();
        let district = store
            .create_unit(unit("D1", UnitLevel::District, None))
            .await
            .unwrap();
        let block = store
            .create_unit(unit("B1", UnitLevel::Block, Some(district.id)))
            .await
            .unwrap();
        let other = store
            .create_unit(unit("D2", UnitLevel::District, None))
            .await
            .unwrap();
        store.assign(7, district.id);
        assert_eq!(ensure_in_scope(&store, 7, block.id).await, Ok(()));
        assert_eq!(
            ensure_in_scope(&store, 7, other.id).await,
            Err(ScopeGuardError::Outside)
        );
    }

    #[tokio::test]
    async fn user_without_assignments_is_refused() {
        let store = MemoryGeoStore::new();
        let district = store
            .create_unit(unit("D1", UnitLevel::District, None))
            .await
            .unwrap();
        assert_eq!(
            ensure_in_scope(&store, 99, district.id).await,
            Err(ScopeGuardError::Outside)
        );
    }
}
