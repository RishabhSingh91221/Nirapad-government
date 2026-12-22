//! Governed change requests on PostgreSQL (NIYANTRAN change engine; v7 gap G24).
//!
//! The rules live in `nirapad_domain::change`. This module loads a request under a row lock,
//! applies one command with the domain rules, and writes back exactly what the rules changed.
//! Every transition, including a refused expiry, is recorded in `change_events`.

pub mod pg;
