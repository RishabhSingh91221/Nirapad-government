# NIRAPAD

District-level flood-risk intelligence and early-warning decision support.

**Operating mode: Phase 0 shadow.** No component dispatches an alert by any path.

This repository is built to the *NIRAPAD System – Final Architecture*.  
A file is complete only when it exists, compiles, its tests pass, and the exact command plus output are recorded in `docs/BUILD-LOG.md`.

## Stack

- Rust modular monolith (`crates/server`) + worker
- Pure domain rules (`crates/domain`) – no I/O
- Shared audit chain (`crates/audit-core`)
- Standalone verifier (`tools/audit-verifier`)
- Shared mobile core via UniFFI (`shared/core`)
- Kotlin / Compose (Android Field & Citizen)
- Swift / SwiftUI (iOS Field & Citizen)
- TypeScript / React (Control Centre)
- Python pipelines
- PostgreSQL 16 + PostGIS

## Build (Stage 0)

```sh
cargo test -p nirapad-domain
cargo test -p nirapad-audit-core
cargo test -p nirapad-mobile-core
cargo run -p nirapad-audit-verifier -- --smoke
```

## Decisions

See `docs/DECISIONS.md`. DEC-001 … DEC-012 are recorded.

## Licence

UNLICENSED – not open source.
