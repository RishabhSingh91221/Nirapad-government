//! Role-based checks.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Viewer,
    Citizen,
    FieldOfficer,
    DataSteward,
    ModelSteward,
    AlertApprover,
    Admin,
    Auditor,
    /// Maintains geographic units and their hierarchy (spec 3.2). Scope still applies.
    GeographyAdmin,
    /// Approves hazard thresholds and index weights for the domain (spec 3.2).
    DomainAdmin,
    /// Read access within a district, enforced through geographic scope (spec 3.2).
    DistrictAdmin,
    /// Break-glass super-administrator (spec 3.2). Holds no standing route access; a dual-control
    /// break-glass procedure, not this role, grants privileged action.
    SuperAdmin,
}

impl Role {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "viewer" => Some(Self::Viewer),
            "citizen" => Some(Self::Citizen),
            "field_officer" => Some(Self::FieldOfficer),
            "data_steward" => Some(Self::DataSteward),
            "model_steward" => Some(Self::ModelSteward),
            "alert_approver" => Some(Self::AlertApprover),
            "admin" => Some(Self::Admin),
            "auditor" => Some(Self::Auditor),
            "geography_admin" => Some(Self::GeographyAdmin),
            "domain_admin" => Some(Self::DomainAdmin),
            "district_admin" => Some(Self::DistrictAdmin),
            "super_admin" => Some(Self::SuperAdmin),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Citizen => "citizen",
            Self::FieldOfficer => "field_officer",
            Self::DataSteward => "data_steward",
            Self::ModelSteward => "model_steward",
            Self::AlertApprover => "alert_approver",
            Self::Admin => "admin",
            Self::Auditor => "auditor",
            Self::GeographyAdmin => "geography_admin",
            Self::DomainAdmin => "domain_admin",
            Self::DistrictAdmin => "district_admin",
            Self::SuperAdmin => "super_admin",
        }
    }

    pub const ALL: [Self; 12] = [
        Self::Viewer,
        Self::Citizen,
        Self::FieldOfficer,
        Self::DataSteward,
        Self::ModelSteward,
        Self::AlertApprover,
        Self::Admin,
        Self::Auditor,
        Self::GeographyAdmin,
        Self::DomainAdmin,
        Self::DistrictAdmin,
        Self::SuperAdmin,
    ];
}

#[derive(Debug, Error, PartialEq)]
pub enum RoleError {
    #[error("role required")]
    Required,
}

pub fn require_role(have: &[Role], need: Role) -> Result<(), RoleError> {
    if have.contains(&need) || have.contains(&Role::Admin) {
        Ok(())
    } else {
        Err(RoleError::Required)
    }
}

pub fn require_any_role(have: &[Role], need: &[Role]) -> Result<(), RoleError> {
    if have.contains(&Role::Admin) || need.iter().any(|r| have.contains(r)) {
        Ok(())
    } else {
        Err(RoleError::Required)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_parse() {
        assert_eq!(Role::parse("data_steward"), Some(Role::DataSteward));
        assert!(Role::parse("nope").is_none());
    }

    #[test]
    fn admin_bypasses() {
        assert!(require_role(&[Role::Admin], Role::AlertApprover).is_ok());
    }

    #[test]
    fn missing_role() {
        assert_eq!(
            require_role(&[Role::Viewer], Role::DataSteward),
            Err(RoleError::Required)
        );
    }
}
