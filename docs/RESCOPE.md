# Re-scoped plan for seven replies (agreed 2026-12-22)

Source of truth: NIRAPAD Final Complete System Architecture v8.0 (functional scope, Section 15 for
"complete"), with the v7.0 gap register where it still applies. Owner decision: re-scope to what
seven replies can finish with recorded evidence. The owner accepts that the 19 subsystems stay
**Partial** at the end of seven replies, with named gaps.

## What "done" means for each item in this plan

An item is done when it has: code (domain rules, persistence and routes where v8 requires them),
tests that run (unit and PostgreSQL where relevant), passing gates (fmt, clippy `-D warnings`,
full test suite), a BUILD-LOG entry, and a status line in docs/GAP-MEASURE.md or docs/V8-TRACE.md.
Nothing is marked Complete for a subsystem unless every Section 15 dimension is met, which this
plan does not attempt.

## The seven replies

| Reply | Goal | Items | Status |
|---|---|---|---|
| 1 | Baseline and measurement | Repair compile break, failing test, clippy gate; rules for change engine, dependency graph, boundary geometry; measurement doc | Done |
| 2 | Governance safety | M2 EMERGENCY approval guard (code and migration 0023 trigger); H1 secret redaction test; H3 checked; kill switch rules | Done; M1 was still open at this v8.0 snapshot and is now closed under v8.1 WP-0. H3, H5, M3, M4 and L9 closed in reply 8 |
| 3 | Change engine and kill switch persistence and routes | Migration 0024 (change requests, approvers, append-only events) and 0025 (kill stops, guarded); PostgreSQL stores with row locks; 6 change tests and 4 kill switch tests; 8 HTTP routes with route-policy entries and step-up | Done. HTTP role, step-up and happy-path tests added in reply A (tests/governance_http.rs) |
| 4 | Ingest completeness | XLSX, Shapefile, GeoPackage, GeoTIFF and NetCDF metadata parsers with size and decompression limits (pure); acquisition source registry with health state | Done, with one named exclusion. Parsers, bounded ZIP reader, XLSX worksheet reading with date conversion, Shapefile record count, NetCDF variables, source registry (migration 0026) and inspect route are in place and tested (reply A). GeoPackage table listing from `gpkg_contents` added in reply 7 (bounded reader, fixture test). Excluded: NetCDF-4 (HDF5) parsing, recorded in V8-TRACE section 5 against UDBHAV |
| 5 | Shared services | Temporal reference (time zones, valid time vs ingestion time); metadata and ontology registry; dependency graph wired to dataset publish with recalculation order; notification transport with no dispatch path; catalogue search | Done with one named gap (reply A). Fixed-offset zones and the valid window are stored and tested; ontology, dependencies (advisory lock 7102), shadow notifications and catalogue search are tested. Ingestion time is stored as `known_as_of` on dataset versions (migration 0031) and exposed on publish and read routes (reply 7 item 6). No gap left in this row |
| 6 | Outputs and API | PRATIVEDAN publication workflow with small-cell suppression; GeoJSON complete; XLSX and PDF caveat template; OpenAPI generated from the route table; Prometheus metrics | Partial. Done in reply 7 Part 1: publication approval (migration 0030, two-person rule, step-up), typed OpenAPI bodies for publication, sources, metadata and change routes, caveat text for non-ASCII, a recorded decision not to add a second metrics listener, refused requests counted in metrics, and kill switch checks on publish and publication routes. Not re-verified in reply 7: how far complementary suppression and GeoJSON RFC 7946 ordering go |
| 7 | Completion and assurance | Control Centre pages for change, kill switch and ingest; i18n parity; audit verifier run on real and altered chains (A7); route and catalogue counts (A5, A6); v8 status table with honest Partial/Complete per subsystem | Done for the prompt's Part 3 items 11 to 15. Vitest and tsc ran; Playwright did not (recorded in BUILD-LOG). Hindi strings for new keys are marked for review, not translated |

Reply 3 carry-over into reply 4: HTTP-level tests for change and kill switch roles and step-up.

**Status after reply 7 (2026-12-22):** replies 3 to 5 are closed with database and HTTP tests. Reply 6 is partial and reply 7 is done for the prompt's items, as the rows above say. Migrations 0030 and 0031 are added; the next free migration number is 0032. The full suite result for this pass is in the BUILD-LOG entry for reply 7.

## Explicitly outside these seven replies

These stay open. Code cannot close them and the owner's rule excludes them:

- Independent penetration test and retest (EXT-001). Deployment (Topology A, restore drill on a real
  host, recovery times) (B3, E1, E2, E3, G47, G19).
- Physical device matrix and the 72-hour offline device test (EXT-002, G6, G17).
- iOS build and iOS tests (macOS only). Android build needs an Android SDK, checked per reply.
- Legal basis, DPIA, data licences, ground truth, owner decisions D1 to D17 and sign-offs (EXT-003 to
  EXT-007).
- Accessibility tester sign-off and Hindi review by a person (G9).
- The full depth of each v8 subsystem (Section 3 of v8). Replies 4 to 6 cover the core chain only.

## v8.1 work-package status

The v8.1 architecture supplied later supersedes the seven-reply sequence above for current
execution. WP-0 is complete: DEC-013 defines M1 and `cargo test --workspace --locked` passed
against a clean PostgreSQL 16/PostGIS 3.4 database (619 passed, 0 failed). WP-1 data trust is in
progress. No subsystem or the overall platform is marked complete by this gate.
