//! Citizen advisories: clustering, review flag at 10 similar.
//! Never changes index, hazard state, or alerts.

pub mod pg;
pub mod service;

pub use pg::PgCitizenStore;
pub use service::{CitizenService, CitizenServiceError, MemoryCitizenStore, Recommendation};
