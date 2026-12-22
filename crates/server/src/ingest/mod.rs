//! Data ingestion (UDMC): inspect, validate, stage, publish.

pub mod csv;
pub mod inspect;
pub mod pg;
pub mod publish;
pub mod schema;
pub mod stage;
pub mod store;
pub mod xlsx;

pub use inspect::{inspect_bytes, InspectError, InspectReport};
pub use publish::{publish_staged, PublishError};
pub use store::{IngestStore, MemoryIngestStore, StagedUpload, UploadStatus};
pub mod adapters;
pub mod geojson;
pub mod jsonl;
pub mod quality;
