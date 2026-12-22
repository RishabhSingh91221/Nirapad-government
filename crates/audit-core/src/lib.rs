//! Hash-chained, length-prefixed, append-only audit core.
//! Shared by the server and the standalone verifier.

#![forbid(unsafe_code)]

pub mod anchor;
pub mod canonical;
pub mod chain;
pub mod checkpoint;
pub mod correlation;

pub use canonical::canonical_encode;
pub use chain::{row_hash, verify_chain, AuditEvent, AuditRecord, ChainError, GENESIS_HASH};
pub use checkpoint::{verify_checkpoint_signature, Checkpoint};
pub use correlation::new_correlation_id;
