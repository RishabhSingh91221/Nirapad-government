//! NIRAPAD pure domain rules. No I/O, no system clock, no network.
//!
//! All functions that need a time receive `now` as Unix seconds (i64).
//! Calendar days are i32 days since 1970-01-01.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub mod access_review;
pub mod alert;
pub mod approval;
pub mod catalogue;
pub mod change;
pub mod citizen;
pub mod classification;
pub mod dependency;
pub mod formats;
pub mod geometry;
pub mod geopackage;
pub mod hazard;
pub mod index;
pub mod ingest;
pub mod killswitch;
pub mod notify;
pub mod ontology;
pub mod pdf_write;
pub mod publication;
pub mod retry;
pub mod scope;
pub mod source;
pub mod spatial_analytics;
pub mod subsystems;
pub mod temporal;
pub mod version;
pub mod xlsx;
pub mod xlsx_write;

pub use alert::{AlertDecision, AlertState, ShadowAlert};
pub use approval::{require_two_person, ApprovalError, ApprovalKind};
pub use citizen::{similar_count_flags, Similarity};
pub use classification::{refuse_restricted, ClassificationError, DataClass};
pub use hazard::{evaluate_transition, HazardState, Hysteresis, ThresholdSet};
pub use index::{compute_index, Component, IndexError, WeightSet};
pub use ingest::{validate_row, IngestReason};
pub use retry::{backoff_secs, RetrySchedule};
pub use scope::{covers, detect_cycle, ScopeError};
pub use version::version_at_least;

pub mod export_format;
pub mod geo_hierarchy;
pub mod schema_fields;
