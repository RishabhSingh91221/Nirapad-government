//! Geography: units, parent chains, scope checks.

pub mod model;
pub mod pg;
pub mod scope_guard;
pub mod store;

pub use model::{GeoError, Unit, UnitLevel};
pub use pg::PgGeoStore;
pub use store::{GeoStore, MemoryGeoStore};
