use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitLevel {
    State,
    District,
    Block,
    Village,
    Ward,
}

impl UnitLevel {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "state" => Some(Self::State),
            "district" => Some(Self::District),
            "block" => Some(Self::Block),
            "village" => Some(Self::Village),
            "ward" => Some(Self::Ward),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Unit {
    pub id: i64,
    pub code: String,
    pub name_en: String,
    pub name_hi: String,
    pub level: UnitLevel,
    pub parent_id: Option<i64>,
    /// Inclusive start day since 1970-01-01.
    pub valid_from: i32,
    /// Exclusive end day since 1970-01-01; None means open-ended.
    pub valid_to: Option<i32>,
}

impl Unit {
    pub fn is_valid_on(&self, day: i32) -> bool {
        day >= self.valid_from && self.valid_to.map(|t| day < t).unwrap_or(true)
    }

    pub fn has_valid_period(&self) -> bool {
        self.valid_to
            .map(|valid_to| valid_to > self.valid_from)
            .unwrap_or(true)
    }

    pub fn period_is_within(&self, parent: &Unit) -> bool {
        if self.valid_from < parent.valid_from {
            return false;
        }
        match (self.valid_to, parent.valid_to) {
            (Some(child_end), Some(parent_end)) => child_end <= parent_end,
            (Some(_), None) | (None, None) => true,
            (None, Some(_)) => false,
        }
    }
}

#[derive(Debug, Error, PartialEq)]
pub enum GeoError {
    #[error("store unavailable")]
    Unavailable,
    #[error("unit not found")]
    NotFound,
    #[error("cycle would be created")]
    Cycle,
    #[error("depth exceeded")]
    DepthExceeded,
    #[error("invalid level")]
    InvalidLevel,
    #[error("validity end must be after validity start")]
    InvalidPeriod,
    #[error("unit validity must be contained by its parent")]
    ParentPeriodMismatch,
    #[error("code already exists")]
    DuplicateCode,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validity() {
        let u = Unit {
            id: 1,
            code: "D1".into(),
            name_en: "District".into(),
            name_hi: "".into(),
            level: UnitLevel::District,
            parent_id: None,
            valid_from: 100,
            valid_to: Some(200),
        };
        assert!(u.is_valid_on(150));
        assert!(!u.is_valid_on(50));
        assert!(!u.is_valid_on(201));
    }
}
