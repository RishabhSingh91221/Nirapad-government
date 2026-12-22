//! Effective-dated geographic hierarchy and crosswalks (spec section 5, G1).
//!
//! Pure rules: parent links carry validity periods, a child has at most one parent at any day,
//! the hierarchy has no cycles, and boundary changes are recorded as crosswalks whose shape must
//! match their kind. Days are counted from 1970-01-01, so comparisons need no calendar library.

use std::collections::{HashMap, HashSet};

use thiserror::Error;

/// A parent link. `valid_to` of `None` means open-ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub child: u64,
    pub parent: u64,
    pub valid_from: i32,
    pub valid_to: Option<i32>,
}

impl Link {
    /// Active on `day` (inclusive start, exclusive end).
    pub fn active_on(&self, day: i32) -> bool {
        day >= self.valid_from
            && match self.valid_to {
                None => true,
                Some(end) => day < end,
            }
    }

    fn overlaps(&self, other: &Link) -> bool {
        let a_end = self.valid_to.unwrap_or(i32::MAX);
        let b_end = other.valid_to.unwrap_or(i32::MAX);
        self.valid_from < b_end && other.valid_from < a_end
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HierarchyError {
    #[error("link {child} -> {parent} ends before it starts")]
    EmptyPeriod { child: u64, parent: u64 },
    #[error("unit {child} has two parents in the same period")]
    OverlappingParents { child: u64 },
    #[error("unit {unit} is its own ancestor")]
    Cycle { unit: u64 },
}

/// Checks a set of parent links: periods are well formed, no child has two active parents at once,
/// and no unit is its own ancestor.
pub fn check_links(links: &[Link]) -> Result<(), HierarchyError> {
    for l in links {
        if let Some(end) = l.valid_to {
            if end <= l.valid_from {
                return Err(HierarchyError::EmptyPeriod {
                    child: l.child,
                    parent: l.parent,
                });
            }
        }
    }
    for (i, a) in links.iter().enumerate() {
        for b in &links[i + 1..] {
            if a.child == b.child && a.parent != b.parent && a.overlaps(b) {
                return Err(HierarchyError::OverlappingParents { child: a.child });
            }
        }
    }
    // Cycle check on the graph of all links. A unit reachable from itself is refused.
    let mut edges: HashMap<u64, Vec<u64>> = HashMap::new();
    for l in links {
        edges.entry(l.child).or_default().push(l.parent);
    }
    for &start in edges.keys() {
        let mut stack = edges.get(&start).cloned().unwrap_or_default();
        let mut seen = HashSet::new();
        while let Some(node) = stack.pop() {
            if node == start {
                return Err(HierarchyError::Cycle { unit: start });
            }
            if seen.insert(node) {
                if let Some(next) = edges.get(&node) {
                    stack.extend(next.iter().copied());
                }
            }
        }
    }
    Ok(())
}

/// The parent of `child` on `day`, if one is active.
pub fn parent_on(links: &[Link], child: u64, day: i32) -> Option<u64> {
    links
        .iter()
        .find(|l| l.child == child && l.active_on(day))
        .map(|l| l.parent)
}

/// How a boundary changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrosswalkKind {
    /// One unit becomes two or more.
    Split,
    /// Two or more units become one.
    Merge,
    /// One unit keeps its area under a new name.
    Rename,
    /// One unit keeps its area under a new official code.
    CodeMigration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crosswalk {
    pub kind: CrosswalkKind,
    pub from: Vec<u64>,
    pub to: Vec<u64>,
    /// Day the change took effect.
    pub effective: i32,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CrosswalkError {
    #[error("a crosswalk needs units on both sides")]
    Empty,
    #[error("a split takes one unit and gives at least two")]
    BadSplit,
    #[error("a merge takes at least two units and gives one")]
    BadMerge,
    #[error("a rename or code migration keeps exactly one unit on each side")]
    BadOneToOne,
    #[error("a unit cannot be on both sides of the same change")]
    SameOnBothSides,
}

/// Checks that a crosswalk has the shape its kind requires.
pub fn check_crosswalk(cw: &Crosswalk) -> Result<(), CrosswalkError> {
    if cw.from.is_empty() || cw.to.is_empty() {
        return Err(CrosswalkError::Empty);
    }
    let from: HashSet<u64> = cw.from.iter().copied().collect();
    // A rename or code migration keeps the same unit identity on both sides by design; only
    // splits and merges must not list a unit as both source and target.
    let same_unit_is_the_point = matches!(
        cw.kind,
        CrosswalkKind::Rename | CrosswalkKind::CodeMigration
    );
    if cw.to.iter().any(|t| from.contains(t)) && !same_unit_is_the_point {
        return Err(CrosswalkError::SameOnBothSides);
    }
    match cw.kind {
        CrosswalkKind::Split if cw.from.len() == 1 && cw.to.len() >= 2 => Ok(()),
        CrosswalkKind::Split => Err(CrosswalkError::BadSplit),
        CrosswalkKind::Merge if cw.from.len() >= 2 && cw.to.len() == 1 => Ok(()),
        CrosswalkKind::Merge => Err(CrosswalkError::BadMerge),
        CrosswalkKind::Rename | CrosswalkKind::CodeMigration
            if cw.from.len() == 1 && cw.to.len() == 1 =>
        {
            Ok(())
        }
        CrosswalkKind::Rename | CrosswalkKind::CodeMigration => Err(CrosswalkError::BadOneToOne),
    }
}

/// Lists the units that a value recorded against `from` maps to after the change. Splits do not
/// divide values here: each target is returned, and the caller must not add them up without a
/// declared allocation rule.
pub fn targets_of(cw: &Crosswalk, from: u64) -> Vec<u64> {
    if cw.from.contains(&from) {
        cw.to.clone()
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(child: u64, parent: u64, from: i32, to: Option<i32>) -> Link {
        Link {
            child,
            parent,
            valid_from: from,
            valid_to: to,
        }
    }

    #[test]
    fn a_child_has_one_parent_on_each_day() {
        let links = vec![link(10, 1, 0, Some(100)), link(10, 2, 100, None)];
        assert!(check_links(&links).is_ok());
        assert_eq!(parent_on(&links, 10, 50), Some(1));
        assert_eq!(parent_on(&links, 10, 100), Some(2));
        assert_eq!(parent_on(&links, 10, -1), None);
    }

    #[test]
    fn overlapping_parents_are_refused() {
        let links = vec![link(10, 1, 0, Some(100)), link(10, 2, 50, None)];
        assert_eq!(
            check_links(&links),
            Err(HierarchyError::OverlappingParents { child: 10 })
        );
    }

    #[test]
    fn empty_period_is_refused() {
        assert!(matches!(
            check_links(&[link(10, 1, 100, Some(100))]),
            Err(HierarchyError::EmptyPeriod { .. })
        ));
    }

    #[test]
    fn cycles_are_refused() {
        let links = vec![
            link(1, 2, 0, None),
            link(2, 3, 0, None),
            link(3, 1, 0, None),
        ];
        assert!(matches!(
            check_links(&links),
            Err(HierarchyError::Cycle { .. })
        ));
    }

    #[test]
    fn split_needs_one_source_and_two_targets() {
        let ok = Crosswalk {
            kind: CrosswalkKind::Split,
            from: vec![1],
            to: vec![2, 3],
            effective: 0,
        };
        assert!(check_crosswalk(&ok).is_ok());
        let bad = Crosswalk {
            kind: CrosswalkKind::Split,
            from: vec![1],
            to: vec![2],
            effective: 0,
        };
        assert_eq!(check_crosswalk(&bad), Err(CrosswalkError::BadSplit));
    }

    #[test]
    fn merge_needs_two_sources_and_one_target() {
        let ok = Crosswalk {
            kind: CrosswalkKind::Merge,
            from: vec![1, 2],
            to: vec![3],
            effective: 0,
        };
        assert!(check_crosswalk(&ok).is_ok());
        let bad = Crosswalk {
            kind: CrosswalkKind::Merge,
            from: vec![1],
            to: vec![3],
            effective: 0,
        };
        assert_eq!(check_crosswalk(&bad), Err(CrosswalkError::BadMerge));
    }

    #[test]
    fn rename_keeps_one_unit_on_each_side() {
        let ok = Crosswalk {
            kind: CrosswalkKind::Rename,
            from: vec![5],
            to: vec![5],
            effective: 0,
        };
        assert!(check_crosswalk(&ok).is_ok());
        let bad = Crosswalk {
            kind: CrosswalkKind::Rename,
            from: vec![5],
            to: vec![6, 7],
            effective: 0,
        };
        assert_eq!(check_crosswalk(&bad), Err(CrosswalkError::BadOneToOne));
    }

    #[test]
    fn a_split_cannot_keep_the_source_as_a_target() {
        let bad = Crosswalk {
            kind: CrosswalkKind::Split,
            from: vec![1],
            to: vec![1, 2],
            effective: 0,
        };
        assert_eq!(check_crosswalk(&bad), Err(CrosswalkError::SameOnBothSides));
    }

    #[test]
    fn targets_are_listed_not_divided() {
        let cw = Crosswalk {
            kind: CrosswalkKind::Split,
            from: vec![1],
            to: vec![2, 3],
            effective: 0,
        };
        assert_eq!(targets_of(&cw, 1), vec![2, 3]);
        assert!(targets_of(&cw, 9).is_empty());
    }
}
