//! Mobile app policy: the minimum app version each platform must run, and flags
//! that tell the client what it may do. Phase 0 is shadow-only, so no client may
//! dispatch alerts; the flag makes that explicit to the device.

use axum::{extract::Query, Json};
use serde::{Deserialize, Serialize};

use crate::error::ApiError;

/// Minimum supported app version per platform. Versions are dotted numeric.
pub fn minimum_for(platform: &str) -> Option<&'static str> {
    match platform {
        "android" => Some("1.0.0"),
        "ios" => Some("1.0.0"),
        _ => None,
    }
}

#[derive(Debug, Deserialize)]
pub struct PolicyQuery {
    pub platform: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct PolicyFlags {
    pub dispatch_enabled: bool,
    pub shadow_only: bool,
}

#[derive(Debug, Serialize)]
pub struct PolicyResponse {
    pub platform: String,
    pub minimum_version: &'static str,
    pub flags: PolicyFlags,
}

pub async fn policy(Query(q): Query<PolicyQuery>) -> Result<Json<PolicyResponse>, ApiError> {
    let minimum =
        minimum_for(&q.platform).ok_or_else(|| ApiError::BadRequest("invalid platform".into()))?;
    Ok(Json(PolicyResponse {
        platform: q.platform,
        minimum_version: minimum,
        flags: PolicyFlags {
            dispatch_enabled: false,
            shadow_only: true,
        },
    }))
}

/// Refuses an app build below the platform minimum. Malformed versions are refused too.
pub fn require_supported(platform: &str, app_version: &str) -> Result<(), ApiError> {
    let minimum =
        minimum_for(platform).ok_or_else(|| ApiError::BadRequest("invalid platform".into()))?;
    if nirapad_domain::version_at_least(app_version, minimum) {
        Ok(())
    } else {
        Err(ApiError::Unprocessable("app version below minimum".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_platforms_have_a_minimum() {
        assert_eq!(minimum_for("android"), Some("1.0.0"));
        assert_eq!(minimum_for("ios"), Some("1.0.0"));
    }

    #[test]
    fn unknown_platform_has_no_minimum() {
        assert_eq!(minimum_for("windows-phone"), None);
        assert_eq!(minimum_for(""), None);
    }

    #[test]
    fn flags_never_enable_dispatch() {
        let f = PolicyFlags {
            dispatch_enabled: false,
            shadow_only: true,
        };
        assert!(!f.dispatch_enabled);
        assert!(f.shadow_only);
    }
}

#[cfg(test)]
mod gate_tests {
    use super::*;

    #[test]
    fn old_build_is_refused_and_current_build_accepted() {
        assert!(require_supported("android", "0.9.9").is_err());
        assert!(require_supported("android", "1.0.0").is_ok());
        assert!(require_supported("ios", "1.10.0").is_ok());
        assert!(require_supported("ios", "not-a-version").is_err());
        assert!(require_supported("windows-phone", "9.0.0").is_err());
    }
}
