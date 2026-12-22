//! Configuration drift (spec sections 3 and 11). An approved baseline is compared with the
//! running configuration on each check. Only SHA-256 fingerprints are stored, never values.
//! Drift opens an incident.

pub mod pg;
pub mod service;

pub use pg::PgDriftStore;
pub use service::{
    diff, fingerprint, fingerprints, Baseline, DriftError, DriftFinding, DriftKind, DriftReport,
    DriftService, DriftStore, MemoryDriftStore, NewCheck,
};
