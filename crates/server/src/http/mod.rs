//! HTTP handlers for each module. Handlers translate only; rules live in domain/services.

pub mod alerts;
pub mod analytics;
pub mod audit;
pub mod auth;
pub mod breakglass;
pub mod citizen;
pub mod field_tasks;
pub mod geo;
pub mod hazard;
pub mod index;
pub mod ingest;
pub mod maps;
pub mod metadata;
pub mod mobile;
pub mod notify;
pub mod passkeys;
pub mod service_identity;
pub mod sources;
pub mod subsystems;
pub mod sync;

/// The shadow banner every privileged response carries. Typed, so the API document describes it.
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct ShadowBanner {
    pub mode: String,
    pub dispatch: bool,
    pub message: String,
}

/// The typed banner used by the schema-backed routes.
pub fn shadow_banner_typed() -> ShadowBanner {
    ShadowBanner {
        mode: "phase0-shadow".to_string(),
        dispatch: false,
        message: "No alerts are dispatched. All approvals remain in shadow.".to_string(),
    }
}

/// Phase 0 shadow banner payload included on privileged responses.
pub fn shadow_banner() -> serde_json::Value {
    serde_json::to_value(shadow_banner_typed()).unwrap_or(serde_json::Value::Null)
}
pub mod access_reviews;
pub mod changes;
pub mod drift;
pub mod incidents;
pub mod killswitch;
pub mod privacy;
pub mod recovery;
