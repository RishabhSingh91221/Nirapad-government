//! Shadow alert workflow. No dispatch state.

pub mod pg;
pub mod service;

pub use service::{AlertService, AlertServiceError, MemoryAlertStore};
