//! Administrative unit scope: covers unit and all descendants.
//! Cycle detection; maximum depth 32.

use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum ScopeError {
    #[error("cycle detected involving unit {0}")]
    Cycle(i64),
    #[error("depth exceeds 32")]
    DepthExceeded,
    #[error("unit {0} not found in hierarchy")]
    NotFound(i64),
}

/// Parent map: unit_id -> parent_id (None for roots).
pub type ParentMap = std::collections::HashMap<i64, Option<i64>>;

/// Returns true if `scope_unit` covers `target` (identical or ancestor of target).
pub fn covers(scope_unit: i64, target: i64, parents: &ParentMap) -> Result<bool, ScopeError> {
    if scope_unit == target {
        return Ok(true);
    }
    let mut current = target;
    let mut depth = 0u32;
    let mut seen = std::collections::HashSet::new();
    seen.insert(current);

    loop {
        depth += 1;
        if depth > 32 {
            return Err(ScopeError::DepthExceeded);
        }
        match parents.get(&current) {
            None => return Err(ScopeError::NotFound(current)),
            Some(None) => return Ok(false), // reached root without finding scope
            Some(Some(parent)) => {
                if *parent == scope_unit {
                    return Ok(true);
                }
                if !seen.insert(*parent) {
                    return Err(ScopeError::Cycle(*parent));
                }
                current = *parent;
            }
        }
    }
}

/// Detect whether adding `child -> parent` would create a cycle.
pub fn detect_cycle(child: i64, parent: i64, parents: &ParentMap) -> Result<(), ScopeError> {
    if child == parent {
        return Err(ScopeError::Cycle(child));
    }
    // Walk from parent toward roots; if we meet child, cycle.
    let mut current = parent;
    let mut depth = 0u32;
    let mut seen = std::collections::HashSet::new();
    seen.insert(child);
    seen.insert(current);

    loop {
        depth += 1;
        if depth > 32 {
            return Err(ScopeError::DepthExceeded);
        }
        match parents.get(&current) {
            None | Some(None) => return Ok(()),
            Some(Some(p)) => {
                if *p == child {
                    return Err(ScopeError::Cycle(child));
                }
                if !seen.insert(*p) {
                    return Err(ScopeError::Cycle(*p));
                }
                current = *p;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ParentMap {
        // 1 (root) -> 2 -> 3
        //          -> 4
        let mut m = ParentMap::new();
        m.insert(1, None);
        m.insert(2, Some(1));
        m.insert(3, Some(2));
        m.insert(4, Some(1));
        m
    }

    #[test]
    fn covers_self_and_descendant() {
        let p = sample();
        assert!(covers(1, 1, &p).unwrap());
        assert!(covers(1, 3, &p).unwrap());
        assert!(covers(2, 3, &p).unwrap());
        assert!(!covers(2, 4, &p).unwrap());
        assert!(!covers(3, 1, &p).unwrap());
    }

    #[test]
    fn cycle_detection() {
        let p = sample();
        assert!(detect_cycle(3, 1, &p).is_ok());
        // Making 1 a child of 3 creates a cycle.
        assert_eq!(detect_cycle(1, 3, &p), Err(ScopeError::Cycle(1)));
    }
}
