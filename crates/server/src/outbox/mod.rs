//! Transactional outbox: claim, heartbeat, complete, retry, dead letter.

pub mod pg;
pub mod store;
pub mod worker;

pub use pg::PgOutbox;
pub use store::{MemoryOutbox, OutboxEvent, OutboxStatus, OutboxStore, MAX_ATTEMPTS};
pub use worker::{handle_once, WorkerError};
