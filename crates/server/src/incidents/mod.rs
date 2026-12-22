//! Incidents (spec section 11): timeline, owner, containment and closure evidence.
//! Lifecycle is open -> contained -> closed. The timeline is append-only in the database.

pub mod pg;
pub mod service;

pub use pg::PgIncidentStore;
pub use service::{
    Incident, IncidentError, IncidentEvent, IncidentService, IncidentStore, MemoryIncidentStore,
    Severity, Status,
};
