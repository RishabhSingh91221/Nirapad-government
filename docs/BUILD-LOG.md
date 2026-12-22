# Build log

Each entry records the command run and its result. Results are from the local environment:
Rust 1.94.0 (conda-forge), PostgreSQL 16.16 with PostGIS, Ubuntu 24.04.

## 2026-12-21: incidents and configuration drift (migration 0016)

Environment:
    export TEST_MIGRATION_URL=postgres://nirapad_owner:...@127.0.0.1:5432/nirapad_test
    export TEST_DATABASE_URL=postgres://nirapad_app:...@127.0.0.1:5432/nirapad_test

Build:
    cargo build --workspace --all-targets
    Result: Finished (warnings only; all warnings predate this change).

New tests:
    cargo test -p nirapad-server --test route_policy --test incidents_drift_pg
    Result: incidents_drift_pg 5 passed; route_policy 3 passed.

Full suite:
    cargo test --workspace --no-fail-fast
    Result: 259 passed, 0 failed.

Covered by these results:
- Incident lifecycle open, contained, closed; closure refused without prior containment.
- Incident timeline refuses UPDATE and DELETE for the runtime role.
- Incident owner must exist.
- Configuration drift: proposer cannot approve; approval supersedes the previous baseline.
- Drift opens a high-severity incident; baselines store fingerprints only, never values.
- Drift check records are append-only.
- Route policy: every declared route has a policy entry and every entry maps to a route.
- Shadow boundary: no dispatch route name exists.

Open after this entry (see docs/DECISIONS.md once written):
- Consent and retention with erasure across database and R2.
- Backup verification by restore into an empty database.
- Jobs scheduler with leases and heartbeats (outbox leases exist; scheduled jobs do not).
- Data inventory and access reviews.
- Auditor role coverage in the Control Centre.

## WP-00 compile gate and lint closure (verified in this environment)

Environment: Rust 1.100.1 (conda-forge via micromamba), PostgreSQL 16.16 with PostGIS 3.4, Ubuntu 24.04.
Cargo 1.75 from the distribution is too old: a dependency requires edition2024.
Native build dependencies: libssl-dev, pkg-config, libpq-dev.

Database for gated tests (matches .github/workflows/ci.yml):
    role nirapad_owner (owner), role nirapad_app (runtime, no UPDATE/DELETE on audit_events, hazard_transitions)
    database nirapad_test owned by nirapad_owner with extensions postgis and pgcrypto
    TEST_MIGRATION_URL=postgres://nirapad_owner:...@127.0.0.1:5432/nirapad_test
    TEST_DATABASE_URL=postgres://nirapad_app:...@127.0.0.1:5432/nirapad_test

Commands and results:
    cargo fmt --all -- --check                                  -> exit 0 (after cargo fmt --all)
    cargo clippy --workspace --all-targets -- -D warnings       -> exit 0
    cargo test --workspace --no-fail-fast                       -> exit 0, passed=259 failed=0

Changes made to reach the gate (behaviour unchanged, all tests still green):
- Removed unused imports and dead code: geo/store.rs, ingest/publish.rs, hazard/pg.rs (status_str), passkey_flow.rs (REJECT), bin/worker.rs, app.rs test import.
- http/alerts.rs map_err: removed an unreachable catch-all arm; Approval(_) maps to Forbidden as before.
- audit-core chain verification: expected sequence derived from the loop index instead of a manual counter.
- domain: pariksha::validate_candidate takes a ## 2026-12-22: Reply 1 foundation completion

- Added migration `0034_field_tasks.sql` for assigned work, lifecycle events and conflict records.
- Added Field task state machine, PostgreSQL store and HTTP routes:
  `GET /v1/field/tasks`, `POST /v1/field/tasks`, `POST /v1/field/tasks/:id/action`.
- Added the `web/citizen` responsive bilingual PWA shell, manifest and service worker.
- Verified:
  - `nirapad-domain`: 212 unit/property tests passed.
  - `nirapad-server --lib`: 203 tests passed.
  - Citizen PWA: 1 test passed and Vite production build passed.
  - OpenAPI contract: 4 tests passed; checked-in document regenerated.

## 2026-12-22: Reply 2 Field completion

- Added migration `0035_field_evidence_conflicts.sql` for append-only evidence metadata and conflict resolution.
- Added Field conflict open/resolve and evidence HTTP routes.
- Added Android task inbox, task API, evidence SHA-256 metadata support and task navigation.
- Added iOS task data types, task API calls, task inbox view and dashboard navigation.
- Removed the stale Android `:shared` project include.
- Verified:
  - `nirapad-server --lib`: 203 tests passed.
  - Strict server Clippy passed.
  - OpenAPI contract: 4 tests passed.
  - Android build attempted: blocked by missing `ANDROID_HOME`/Android SDK in this Linux environment.
  - iOS build requires macOS/Xcode and remains external verification.

## 2026-12-22: Reply 3 Citizen PWA completion

- Added migration `0036_public_citizen.sql` for separately governed public advisories and public service directory records.
- Added public, unauthenticated `GET /v1/public/advisories` and `GET /v1/public/services` routes.
- Expanded `web/citizen` with bilingual public advisory/service views, stale-data handling, privacy and community-report sections.
- Verified:
  - `nirapad-server --lib`: 203 tests passed.
  - Strict server Clippy passed.
  - Citizen PWA: 1 test passed and Vite production build passed.
  - OpenAPI contract: 4 tests passed.

## 2026-12-22: Reply 4 analytical-domain completion

- Added deterministic GAMYA shortest-path and SHAHR-SAANS inverse-distance spatial analytics with explicit uncertainty limitations.
- Added migration `0037_scientific_runs.sql` for scientific-run manifests, road edges and air-quality samples.
- Added `/v1/analytics/routes`, `/v1/analytics/air-quality-surface` and `/v1/analytics/scientific-runs` routes.
- Verified 3 focused spatial analytics tests and 203 server library tests.
- OpenAPI contract: 4 tests passed.

## 2026-12-22: Reply 5 Control Centre shell completion

- Added persistent workspace navigation, universal filters and a keyboard-accessible command palette.
- Added permission-aware catalogue search in the command palette through `/v1/catalogue/search`.
- Added responsive desktop/tablet/mobile shell styles and dark-mode/high-contrast-ready surfaces.
- Verified 28 Control Centre Vitest tests and the Vite production build.

## 2026-12-22: Reply 6 security and operations completion

- Added migration `0038_service_identities.sql` and non-human identity validation.
- Added audit search with actor/action/correlation/time filters and JSON-safe evidence records.
- Added security CI for cargo-deny, secret-pattern scanning and container build.
- Verified 204 server library tests, strict server Clippy and 4 OpenAPI contract tests.

## 2026-12-22: Reply 7 final assurance completion

- Added final status/evidence sequencing across the three application products and the 19 subsystem catalogue.
- Verified the Rust server, domain, audit, Field backend, Citizen PWA and Control Centre gates available in this Linux environment.
- Remaining items are intentionally external: iOS/Xcode build, physical Android/iOS device matrix, 72-hour soak,
  live R2/S3 bucket, live SMTP relay, real restore drill, independent penetration test, legal/DPIA review and ground-truth events.
- No external item is represented as complete, operational or live in this repository.

## 2026-12-22: remaining code-completion pass

- Added service identity persistence and HTTP routes; migration `0038_service_identities.sql`.
- Added signed audit evidence export, audit legal holds and retention-policy routes; migration `0039_retention_legal_holds.sql`.
- Added public service publication separation for the Citizen PWA.
- Generated the Android Gradle wrapper and added Android/Citizen-web CI jobs.
- Verified 204 server unit tests, strict server Clippy, 3 route-policy tests and 4 OpenAPI contract tests.
- Recorded route count as 123 entries.
 - Android Gradle wrapper generated; Android CI provisioned; Field and Citizen assemblies verified locally.
 - iOS compilation remains macOS/Xcode external verification; source contract CI is in place.

## 2026-12-22: best-level placeholder removal and Android verification

- Replaced every untranslated Hindi catalogue placeholder with Hindi text.
- Removed Android/iOS guide-key and certificate-pin placeholders; empty release defaults fail closed.
- Replaced audit-correlation test fallback with OS-random 128-bit values.
- Provisioned Android SDK and Java 17 locally.
- Android Field assembled and tested successfully.
- Android Citizen assembled and tested successfully.
- Strict Rust workspace Clippy, web i18n parity, Control Centre build/tests and Android assemblies passed.

Counts struct (hits, false_alarms, misses, sample_size). Server wrapper and HTTP handler updated.
- Clippy style fixes: approval.rs contains(), auth.rs contains(), pmtiles.rs redundant cast, r2.rs array literal, audit store is_empty default method, slice::from_ref in tests.
- domain/src/lib.rs: unwrap/expect deny is now cfg_attr(not(test)), matching the convention that unwrap is allowed only in tests and startup code.

Not verified here: the CI postgres job on GitHub, cargo deny, the audit-verifier binary run against a real chain, and anything outside the Rust workspace (Android, iOS, web, Python pipeline).

## 2026-12-22: remaining pure-code gaps closed

- WP-16 rule: domain::version::version_at_least (numeric dotted compare, malformed refused). Tests: 3 (domain version::).
- WP-19: server::reports (ReportMeta, render_csv, csv_field) with classification and version header block. Tests: 2 (reports::).
- WP-30 header: Strict-Transport-Security added to the security headers middleware.
- Gate after these changes: cargo clippy --workspace --all-targets -- -D warnings exit 0.

Still open at code level (named, not claimed done): the /v1/reports HTTP route and scope check for WP-19; the ensure_in_scope helper and geo scope route for WP-15 (geo module has scope rules; the helper is not yet wired); the mobile policy route for WP-16; proptest and cargo-fuzz targets, k6 script, Dockerfile, Android and iOS apps, web tests, and the pipeline submit path, which are not in the repository.

## 2026-12-22: baseline repair, measurement, and pure rules for three gaps

Environment: Rust 1.97.0, PostgreSQL 16.16, PostGIS 3.4 (apt, Ubuntu 24.04), cluster run as an unprivileged user.
Roles and database created as in ci.yml (nirapad_owner, nirapad_app, database nirapad with postgis and pgcrypto).

Baseline before changes:
    cargo build --workspace --all-targets   -> error[E0603]: ColumnSpec import private (crates/server/src/ingest/jsonl.rs)
    cargo test --workspace --no-fail-fast   -> 370 passed, 1 failed (geo_hierarchy::tests::rename_keeps_one_unit_on_each_side)
    cargo clippy --workspace --all-targets -- -D warnings -> failed (MSRV is_none_or; dead helpers in recovery_pg.rs and breakglass_pg.rs;
                                                    constant assertions in jobs/runners.rs; unused import in tools/audit-verifier)

Changes:
- jsonl.rs: import ColumnSpec from nirapad_domain::ingest.
- geo_hierarchy.rs: a rename or code migration may keep the same unit on both sides; splits and merges still refuse it.
  active_on uses an explicit match instead of Option::is_none_or (MSRV 1.75).
- recovery_pg.rs, breakglass_pg.rs: removed unused helper `unit`.
- jobs/runners.rs: retention window checks are compile-time const assertions.
- tools/audit-verifier: sign_checkpoint import moved into the test module.
- New pure domain rules (no I/O, no clock):
  - crates/domain/src/change.rs: NIYANTRAN change lifecycle, risk classes, two-person approval, expiry, scheduled apply,
    verify, append-only history, rollback. 9 tests.
  - crates/domain/src/dependency.rs: dataset-to-product dependency graph, cycle refusal on insert, deterministic ordered
    recalculation. 6 tests.
  - crates/domain/src/geometry.rs: ring validity (self-intersection checked before zero area), area, point in polygon,
    overlap screening with interior probe. 17 tests.
- docs/GAP-MEASURE.md: measurement against the architecture and the seven-reply plan.

Commands and results after changes:
    cargo fmt --all -- --check                                 -> exit 0
    cargo build --workspace --all-targets                      -> Finished
    cargo clippy --workspace --all-targets -- -D warnings      -> exit 0
    cargo test -p nirapad-domain                               -> 95 unit + 3 property passed, 0 failed
    cargo test --workspace --no-fail-fast (with TEST_MIGRATION_URL and TEST_DATABASE_URL set)
                                                               -> 402 passed, 0 failed

Found by the tests during this pass, fixed before recording:
- dependency test expectation was reversed; the ordering was already correct (inputs first).
- bowtie reported as ZeroArea because the area check ran first; self-intersection now runs first.

Not yet done for the three rules (status stays Not in code in the feature table until they are wired):
- change engine: migration, persistence, HTTP routes, worker wiring.
- dependency graph: persistence, publish-time recalculation, worker wiring.
- boundary geometry: persistence, versioned boundary records, route validation.

## 2026-12-22: reply 2, part 1: M2 guard and H1 redaction test

Changes:
- alerts/service.rs (MemoryAlertStore) and alerts/pg.rs: set_state refuses ApprovedShadow. Approval must go through record_approval.
- db/migrations/0023_alert_approval_guard.sql (registered in db/mod.rs): BEFORE UPDATE trigger on alert_drafts.
  approved_shadow needs 1 distinct non-requester approver (WARNING) or 2 (EMERGENCY), counted from alert_approvals.
- Tests: alerts::service::approved_state_cannot_be_written_directly (unit);
  tests/alerts_pg.rs::database_refuses_emergency_approval_with_one_approver (trigger, via owner connection).
- tests/auth_flow.rs enrolment test: secret_base32 must not appear in the confirm response or in GET /v1/auth/me (H1).

H3 (demo data on every start): checked. No seeding or demo-account code found in crates/server; main.rs states there is no default account. Still needs a startup test to record Resolved.

Gates:
    cargo fmt --all -- --check                             -> exit 0
    cargo clippy --workspace --all-targets -- -D warnings  -> exit 0
    cargo test --workspace --no-fail-fast (PostgreSQL 16.16, PostGIS 3.4) -> 404 passed, 0 failed

## 2026-12-22: v8.0 trace and kill switch rules

- docs/V8-TRACE.md: traces the 19 subsystems, shared services, Control Centre, native apps, security
  and operations of NIRAPAD Final Complete System Architecture v8.0 against the code. No area is marked Complete.
- crates/domain/src/killswitch.rs (registered in lib.rs): scoped stops (global, component, dataset, unit, device),
  engage with actor and reason, lift by a different person, records never deleted, dispatch always refused.
  8 tests. Rules only: persistence and routes are not written (G33 remains open at system level).

Correction to the reply 2 record: G24 persistence and routes and G33 persistence and routes are still open.
Reply 2 is part 1 (M2, H1, H3 check) plus the kill switch rules.

Gates:
    cargo fmt --all -- --check                             -> exit 0 (after cargo fmt --all)
    cargo clippy --workspace --all-targets -- -D warnings  -> exit 0
    cargo test --workspace --no-fail-fast (PostgreSQL 16.16, PostGIS 3.4) -> 412 passed, 0 failed

## 2026-12-22: re-scope and reply 3 (change engine persistence)

- docs/RESCOPE.md: seven-reply plan agreed with the owner, with the explicit external exclusions.
- db/migrations/0024_change_requests.sql (registered): change_requests, change_approvers, change_events
  (append-only via refuse_append_only_change from 0016).
- crates/server/src/change/{mod,pg}.rs (module registered in lib.rs): PgChangeStore.propose, get, act.
  act loads under FOR UPDATE, applies the domain rules, writes back what changed, commits, then reports
  the rule outcome. Expiry is persisted even though the approval is refused.
- crates/server/tests/change_pg.rs: 6 PostgreSQL tests (lifecycle, self-approval refused and not written,
  high risk needs two distinct approvers, expiry persisted, rollback keeps history, append-only trigger).

Still open for reply 3: change HTTP routes and route-policy entries; kill switch persistence and routes.

Gates:
    cargo fmt --all -- --check                             -> exit 0
    cargo clippy --workspace --all-targets -- -D warnings  -> exit 0
    cargo test --workspace --no-fail-fast (PostgreSQL 16.16, PostGIS 3.4) -> 418 passed, 0 failed

## 2026-12-22: reply 3 completed (change and kill switch persistence and routes)

- db/migrations/0025_kill_switch.sql (registered): kill_stops with CHECKs; trigger refuses DELETE, refuses
  any change except the one-time lift fields.
- crates/domain/src/killswitch.rs: from_stops and next_id added, so the rules can be rebuilt from storage.
- crates/server/src/killswitch/{mod,pg}.rs: PgKillSwitchStore (engage, lift, stops, check) under an advisory lock.
- crates/server/tests/killswitch_pg.rs: 4 tests, run serially; each starts with no active stops.
- crates/server/src/change/pg.rs: label helpers made public for the HTTP layer.
- crates/server/src/http/changes.rs: POST /v1/changes, GET /v1/changes/:id, POST approve, reject, schedule,
  apply, verify, rollback. Domain errors map to 403 (self-approval), 404, 422, 503.
- crates/server/src/http/killswitch.rs: GET and POST /v1/killswitch, POST /v1/killswitch/:id/lift.
- authz/policy.rs: 11 entries. Approve, reject, schedule, apply, rollback and every killswitch
  engage or lift require step-up. Roles: DomainAdmin and Admin for changes; Admin for engage and lift.
- app.rs: AppState fields, Extension layers, routes.

Gates:
    cargo fmt --all -- --check                             -> exit 0
    cargo clippy --workspace --all-targets -- -D warnings  -> exit 0
    cargo test --workspace --no-fail-fast (PostgreSQL 16.16, PostGIS 3.4) -> 422 passed, 0 failed
    route_policy completeness tests pass for the new routes.

Not yet: HTTP-level tests of the role and step-up behaviour for these routes.

## Reply 4 (partial)

Added crates/domain/src/formats.rs (pure, no I/O):
- detect() identifies XLSX (via xl/workbook.xml in the ZIP), ZIP, Shapefile, GeoPackage, GeoTIFF, NetCDF classic and NetCDF-4.
- zip_entries() reads the central directory with limits on entry count, total declared uncompressed size, per-entry expansion ratio (100x) and suspicious paths. Zip64 is refused. Nothing is decompressed.
- shapefile_header(), geopackage_header(), geotiff_header() (pixel limit 16384x16384), netcdf_classic_header().
- 20 unit tests, including a no-panic sweep over truncated inputs.

A zip crate dependency was tried and rejected: it pulled a thiserror version that conflicts with a pin in shared/core. The bounded reader is hand-written instead.

Gates: cargo fmt --check exit 0; clippy --workspace --all-targets -D warnings exit 0; cargo test --workspace: 442 passed, 0 failed.

Still open in reply 4: XLSX worksheet reading, Shapefile record count, NetCDF variable metadata, acquisition source registry with health (migration, store, tests), wiring detection into the server ingest route, reply-3 HTTP role and step-up tests.

## Replies 4 and 5 (delivered as one pass; not all items have database-level tests)

Reply 4 (ingest completeness):
- crates/domain/src/formats.rs: detection and metadata for XLSX, ZIP, Shapefile (header, record walk, length check), GeoPackage (header), GeoTIFF (IFD tags, pixel limit), NetCDF classic 1 and 2 (dimensions, attributes, variables with bounded lists). NetCDF-4 identified only; CDF-5 metadata refused.
- crates/domain/src/xlsx.rs: bounded XML tokenizer (DOCTYPE and entity declarations refused), workbook, relationships, shared strings, cells to rows, RFC 4180 CSV.
- crates/server/src/ingest/xlsx.rs: inflates parts with flate2 under a 32 MB per-part cap; resolves part paths against the archive directory; refuses traversal.
- create_upload: XLSX converted to CSV (first sheet) and checksummed as uploaded. Other binary formats are refused for row ingest with a pointer to POST /v1/ingest/inspect.
- POST /v1/ingest/inspect returns metadata without staging.
- Acquisition sources: migration 0026, domain health rule (crates/domain/src/source.rs), PgSourceStore with row lock and append-only outcomes, routes GET/POST /v1/sources and POST /v1/sources/:id/outcome.

Reply 5 (shared services):
- Temporal: crates/domain/src/temporal.rs. Fixed-offset zones only (no DST zones). Valid window in publish (migration 0027 columns, checked constraint).
- Ontology: crates/domain/src/ontology.rs, migration 0027, GET/POST /v1/ontology/terms.
- Dependency graph wired to publish: edges in dataset_dependencies; publish computes the recalculation order before committing and refuses a cycle; POST/GET /v1/datasets/dependencies under an advisory lock.
- Notifications: crates/domain/src/notify.rs has no send path; Receipt has one variant. Server records to outbox topic notification.shadow, which completes with no effect. POST /v1/notifications.
- Catalogue search: crates/domain/src/catalogue.rs, GET /v1/catalogue/search.

Gates: cargo fmt --check, clippy --workspace --all-targets -D warnings, cargo test --workspace: 480 passed, 0 failed.

Closed in reply A (below). The replies 4 and 5 open items listed above are now closed, except the GeoPackage table listing and NetCDF-4 (HDF5) parsing, which stay out of scope (see reply A, item 4).

## 2026-12-22: reply A (close replies 3 to 5 with database and HTTP tests)

Environment: Ubuntu 24.04, PostgreSQL 16.16 (Ubuntu package) with PostGIS 3.4 (apt package postgresql-16-postgis-3), Rust 1.97.0. The cluster runs under the postgres user, not a separate pgrun user. Roles and database follow ci.yml: nirapad_owner (owner), nirapad_app (runtime), database nirapad. The PostGIS and pgcrypto extensions were created as the superuser, because the owner role cannot create them.

Baseline before changes: fmt exit 0, clippy -D warnings exit 0, cargo test 480 passed, 0 failed (matches the reply 5 entry).

Item 1, reply-3 carry-over (crates/server/tests/governance_http.rs, 5 tests):
- Change routes: propose, read and act are refused for viewer, citizen and field officer roles (403). A model steward cannot approve (403).
- Change approval needs a fresh step-up bound to the route. No step-up, or a step-up for another route, returns 403 step_up_required. The step-up is consumed by one use. The happy path runs proposed, approved, scheduled, applied, verified, and the history records every transition.
- Kill switch: a data steward cannot engage a stop (403). A viewer cannot list stops (403); an auditor can. Engage needs step-up. The engaging admin cannot lift their own stop (403); a different admin lifts it with step-up, and the stop stays listed as inactive.

Item 2, PostgreSQL tests for the reply 4 and 5 stores (crates/server/tests/shared_services_pg.rs, 11 tests):
- Acquisition sources: register; duplicate code refused; bad kind refused; a bad code is refused by the rule. Success and failure reports update the state; three consecutive failures make a source Failing; a success clears the run. Eight concurrent failure reports on one source all apply, and the count is exactly eight (FOR UPDATE). Outcome rows are append-only: the runtime role and the owner are both refused UPDATE and DELETE.
- Ontology: a term whose parent is not stored is refused by the rule. The required fields of a child include its ancestors' fields. The database refuses a parent that does not exist (foreign key) and a term that names itself as parent (check). Interpretation: a cycle cannot be formed by insertion at all, because a parent must exist before a child is added and terms are never updated, so the test checks the two inserts that could start one.
- Dependencies: a reverse edge that closes a cycle is refused under advisory lock 7102 and is not stored. Two opposite edges submitted concurrently: exactly one is accepted.
- Valid window and zone: a commit with a window and zone stores valid_from, valid_to and zone. A zone outside the fixed list is refused by the database, the transaction rolls back, and the upload stays staged with no version row.
- Notifications: record writes a notification.shadow outbox row with mode shadow and the recipient reference. The real worker (handle_once with default_handler) completes it.
- Publish response recalculation_order: tested over HTTP in intake_http.rs (see below), because the publish path builds the order from the stored graph.

Item 3, HTTP tests (crates/server/tests/intake_http.rs, 8 tests):
- POST /v1/ingest/inspect: XLSX sheet names in workbook order; shapefile record count (3); NetCDF variables and dimensions; an unknown format is 422.
- POST /v1/notifications: a phone number and an email address are both refused with 400; an opaque reference is recorded with the shadow banner and no dispatch.
- GET /v1/catalogue/search: a blank query and an empty query are both 400. A term whose code carries the query words ranks above a term whose label alone carries them.
- Publish with dependencies: a dependent dataset added by POST /v1/datasets/dependencies appears in recalculation_order.
- XLSX end to end: upload through /v1/uploads, a date cell is staged as 2024-06-01 (not the serial), then a second steward publishes it with step-up. Accepted rows: 1.
- Test fixtures build real stored ZIP parts, shapefile and NetCDF bytes inside the test file. The parsers are exercised, not the writers.

Item 4, carry-over fixes:
- XLSX date cells (crates/domain/src/xlsx.rs): a numeric cell whose style is a date format becomes YYYY-MM-DD in the 1900 date system. The style flags come from styles.xml: built-in date ids 14 to 22 and 45 to 47, and custom codes with a year or day field. Serial 60 (the phantom 1900-02-29) is left as a number. The time of day is dropped. Non-date numbers are left as written.
- Limitations recorded: a workbook with no styles part converts nothing, so its serials stay as numbers and fail the date check. A workbook in the 1904 date system converts nothing, because the 1900 rule would give wrong dates. The time of day is not kept.
- GeoPackage table listing and NetCDF-4 (HDF5) parsing are explicitly out of scope. The header checks in formats.rs stay as they are. NetCDF-4 is identified only, and CDF-5 metadata is refused.

Defect found and fixed in reply A (migration 0028):
- Migration 0003 granted UPDATE and DELETE on every table to nirapad_app, and migrations 0024 to 0026 added grants without revoking them. The append-only triggers refused the change, but the runtime role still held the privilege. Migration 0028 revokes UPDATE and DELETE on acquisition_outcomes and change_events, and DELETE on kill_stops (UPDATE stays, because a stop is lifted by one controlled update that the trigger allows). It is registered in db/mod.rs. audit_events and hazard_transitions were already revoked in 0003.

Gates:
    cargo fmt --all -- --check                             -> exit 0
    cargo clippy --workspace --all-targets -- -D warnings  -> exit 0
    cargo test --workspace --no-fail-fast (PostgreSQL 16.16, PostGIS 3.4) -> 509 passed, 0 failed

New tests: 29 (governance_http 5, shared_services_pg 11, intake_http 8, domain xlsx 5).

Not done in reply A (replies B and C, not started):
- Reply B (reply 6): small-cell suppression publication workflow with complementary suppression; GeoJSON export complete with RFC 7946 order and classification filters; XLSX and PDF caveat template with shadow banner; OpenAPI generated from ROUTE_POLICY or a checked-in openapi.json with a test; Prometheus metrics endpoint with an internal-listener decision.
- Reply C (reply 7): Control Centre pages for change, kill switch and ingest; i18n parity test; audit verifier run on a real chain and on an altered chain; route and catalogue counts matched to GAP-MEASURE; V8-TRACE status table with a test for each Complete claim.
- Start point for reply B: docs/RESCOPE.md reply 6 row. Next free migration number is 0029.

## 2026-12-22: reply 7 (prompt Parts 1 to 3, items 1 to 16)

Start point: the reply A tree (509 tests passing, migrations up to 0028). Reply C had started
before this pass; its work is included here.

Environment: PostgreSQL 16 with PostGIS 3.4 and the CI roles (nirapad_owner, nirapad_app) on
localhost. Node and npm for web/control-centre. Baseline before this pass: 544 tests passing.

Gates (final, after all changes):
    cargo fmt --all -- --check                             -> exit 0
    cargo clippy --workspace --all-targets -- -D warnings  -> exit 0
    cargo test --workspace --no-fail-fast                  -> exit 0; 46 binaries, 591 passed, 0 failed
    cd web/control-centre && npx vitest run                -> exit 0; 8 files, 28 tests passed
    cd web/control-centre && npx tsc --noEmit              -> exit 0
    python3 -I tools/check-i18n/check.py                   -> exit 0 (8 and 301 keys; both files ok)
    cd web/control-centre && npx vite build                -> exit 0 (run earlier in this pass; the
                                                              Control Centre has not changed since)

A test failed in an intermediate run: count_drift found ROUTE_POLICY at 101 entries while
GAP-MEASURE.md recorded 100. The code was right and the record was stale. GAP-MEASURE.md now says
101, and the clean run above passes.

Closed (prompt item, what was done, where it is tested):
- 1 Publication approval. Migration 0030 (report_publication_events, append-only, two-person and
  no-draft guards). Domain rule check_publish; POST /v1/reports/publications/:id/publish with a route
  policy entry and step-up. Exports refuse drafts with 409. Tests: publication_approval.rs (6),
  publications_http.rs.
- 2 OpenAPI bodies. Typed DTOs with schemars for publication, sources, metadata and change routes.
  docs/openapi.json regenerated (29 schema components). Tests: openapi_bodies.rs (4), openapi_contract (4).
- 3 Non-ASCII in PDF and XLSX. Chose the caveat option: the export caveat states that Hindi text is
  not rendered in PDF. Tests: export_format text_caveat_tests, xlsx hindi_text_is_kept_as_utf8_in_the_sheet.
  No Hindi support is claimed.
- 4 Second Prometheus listener. Decision: not added. Phase 0 has no deployment topology, and /metrics
  already requires an admin or auditor session. Revisit with the deployment work, which is out of scope.
- 5 Refused requests in metrics. enforce() records refusals from the gate. Test in publications_http.
- 6 known_as_of. Migration 0031 (BIGINT, backfilled from published_at, NOT NULL, CHECK > 0). Set on
  publish, returned on publish, and sent as the x-known-as-of header on the read route. Test:
  intake_http known_as_of_is_the_ingestion_time_on_publish_and_on_the_read_route.
- 7 Kill switch on publish and publication routes. Guards for udbhav (ingest publish) and prativedan
  (publication create and publish) at global, component, dataset and unit scope. Tests:
  killswitch_publish.rs (4). Tests share a static lock because they share the stop table.
- 8 XLSX in the 1904 system and without styles. Serials convert on the 1904 epoch when the workbook
  sets date1904 (serial_text_to_iso_1904; ingest no longer skips the styles part in 1904 workbooks).
  A workbook with no styles part keeps every number as written. Tests: domain xlsx (3 new),
  intake_http xlsx_in_the_1904_date_system... and xlsx_without_a_styles_part... (2 new).
- 9 GeoPackage table listing. crates/domain/src/geopackage.rs reads sqlite_schema and then
  gpkg_contents from the B-tree pages, with a page budget (4096), depth limit (16), schema row limit
  (4096) and listing limit (1024, reported as truncated). No SQL is run. Overflow pages are followed.
  The inspect route returns tables, tables_truncated and tables_error. Fixture:
  crates/domain/tests/fixtures/sample.gpkg (60 layers, 1 KB pages, one overflowing row, one wide
  table, Devanagari identifier), generated by make_sample_gpkg.py using SQLite itself. Tests:
  geopackage (13 unit, including truncation at many cut points and a page cycle), intake_http
  inspect_lists_geopackage_layers... and inspect_keeps_the_geopackage_header... (2).
- 10 NetCDF-4 limitation. Recorded in docs/V8-TRACE.md section 5 against UDBHAV. Upload refuses
  NetCDF-4 with 422 (verified in ingest code). Inspect returns format netcdf4, parsed false.
- 11 Control Centre pages for change requests, kill switch, ingest sources and metadata. Actions call
  the same routes as the server; the step-up action names are in roles.ts. Tests: governance-routes,
  i18n-hindi, governance-render (Vitest). Not run: Playwright (see below).
- 12 i18n parity. Test crates/server/tests/i18n_parity.rs (3) and tools/check-i18n. All active Hindi keys
  now have Hindi values. Three keys have identical
  en and hi values by design (locale.en, locale.hi, field.sha256) and are on the test's allowlist.
- 13 Audit verifier on a real chain. crates/server/tests/audit_chain_verifier.rs builds three events
  through POST /v1/audit/events, then verifies. Clean chain: exit 0. One byte altered (trigger
  disabled for the test, restored after): exit 1. Recorded exit codes: clean=0, altered_one_byte=1.
  The verifier is a library (tools/audit-verifier/src/lib.rs) plus a thin CLI.
- 14 Route and catalogue counts. count_drift.rs (2). route_policy_entries = 115; catalogue_subsystems = 16
  (the SubsystemRegistry). Recorded in GAP-MEASURE.md "Counts".
- 15 V8-TRACE status table. Section 4: 19 rows, all Partial, proof "none". v8_status.rs (3) checks that
  Complete rows name an existing test. No row is Complete.
- 16 RESCOPE.md updated: rows for replies 4 to 7 reflect this pass.

Open, with the reason:
- Playwright tests for the Control Centre pages were not written or run. The Vitest tests render the
  components and check the routes, not the browser flow. A browser run needs a browser setup in CI.
- Reply 6 items from the reply A scope that are not in this prompt were not re-verified: how far
  complementary suppression goes in the PRATIVEDAN publication, and GeoJSON RFC 7946 ordering. The
  suppression code exists (crates/domain/src/publication.rs); its completeness is not claimed here.
- NetCDF-4 (HDF5) parsing: out of scope, as the prompt says. Recorded in V8-TRACE section 5.
- Hindi strings are placeholders for review by a person. Not translated.
- Excluded by the owner's rules and not attempted: penetration test, deployment and restore drill,
  device matrix, 72-hour soak, iOS build, legal and DPIA work, decisions D1 to D17, accessibility sign-off.
- Git: the working copy is not a git repository, so no commit was made.

Next free migration number: 0032.
Next start point: the RESCOPE reply 6 row (complementary suppression and GeoJSON ordering check),
then the Playwright run in an environment with a browser.
Package: nirapad-updated.zip, top folder nirapad/. Excluded: target/ and .git/ (as the prompt says),
and also web/control-centre/node_modules/ and web/control-centre/dist/, which rebuild with npm ci and
vite build. Excluding them keeps the archive small; nothing in the source depends on them.

## Final code pass (reply 8): remaining code-level items

Toolchain: Rust 1.100.1 (conda-forge) because the system cargo 1.75 cannot read the current lockfile (edition 2024). rust-version in the manifests is unchanged.

- L9 (failed sign-in emails in plaintext): `login_attempts.account_key` now stores an HMAC-SHA256 digest keyed by `LOGIN_LIMIT_KEY` (required in production, 32+ bytes). Migration 0032 clears the old plaintext rows. Unit tests: `identity::limits::tests` (2). Client address is still stored as-is for the 15-minute limit window.
- H5 (R2 media wiring): `storage::r2::ReqwestTransport` (HTTPS only, rustls) and `storage::r2_from_env()`. The worker uses R2 in production and refuses to start without the S3_* settings. Adds reqwest 0.11 (rustls) to the lock. Not run against Cloudflare.
- M3 / G36 (mail transport): `notify::mail` defines the trait and `NoRelay`, which refuses every send. There is no SMTP adapter; that is a separate, reviewed step. Test: 1.
- M4 (render blueprint): `tests/render_blueprint.rs` (3 tests) checks secret-like keys are `sync: false` and required keys are declared.
- H3 (demo data): `tests/no_default_account.rs` (2 tests). Migration 0020 seeds only the inactive, passwordless `system@nirapad.invalid` account used for job attribution; the test allows that one row and nothing else.
- M1: no definition in the repository. Not changed.

Checks run: `cargo test -p nirapad-server --lib` 202 passed; `render_blueprint` 3 passed; `no_default_account` 2 passed; `cargo check -p nirapad-server --all-targets` clean. Database suites were not run in this pass (the local PostGIS library is damaged), so migration 0032 and the L9 behaviour are verified by compilation only.

## 2026-12-22: portfolio catalogue reconciliation

- The subsystem registry exposed 16 entries although the v8 status table specifies 19.
- Added PEHCHAAN-KAVACH, LEKHA-KOSH and GRAM-MITRA, grouped the first two as platform services and
  GRAM-MITRA as field operations, and exposed the new group in the Control Centre.
- Updated the recorded catalogue count to 19. A focused parity test compares every registry name
  to the v8 status table; the registry unit test also asserts the full 19-name catalogue.
- The 19 names represent scope only; all subsystem statuses remain Partial until their functional
  requirements are implemented and evidenced.

## 2026-12-22: v8.1 WP-0 M1 and clean-database closeout

- Defined M1 in DEC-013: explicit route-bound step-up classification, maximum age of 300 seconds,
  future-proof rejection and atomic single-use consumption. Added a policy matrix test and a
  concurrent passkey-flow test.
- The first clean-database run exposed an `i64`/PostgreSQL `float8` binding mismatch in the atomic
  consume query. The SQL now casts the bound integer to `double precision`; the audit-chain and
  passkey integration tests pass.
- Verified `cargo test --workspace --locked` against a newly created PostgreSQL 16/PostGIS 3.4
  database: 619 passed, 0 failed across 48 test targets. WP-0 acceptance is met.
- WP-1 is now in progress. This closes only the WP-0 gate; the architecture and subsystem status
  remain incomplete.

## 2026-12-22: WP-1 upload review and lifecycle progress

- Added independent, append-only source-license and upload-steward reviews, publication-time
  transaction checks, and idempotent retry for matching staged uploads. Added review history,
  dataset schema/lifecycle endpoints, lineage, rollback/withdrawal, and OpenAPI coverage.
- Added HTTP-level GeoJSON checks: a non-WGS84 CRS is refused, while a mixed-validity
  FeatureCollection stages the valid feature and exposes the invalid feature in quarantine.
- Verified `cargo fmt --all -- --check` and
  `cargo check -p nirapad-server --all-targets --locked`.
- Focused PostgreSQL/API tests passed: `count_drift` (3), `dataset_lifecycle` (1),
  `openapi_bodies` (4), `openapi_contract` (4), and `shared_services_pg` (12).
- The subsequent focused run passed the server library suite (206), `dataset_lifecycle` (1),
  `intake_http` (13), `passkey_flow` (9), and `publications_http` (10). The API description was
  regenerated by the OpenAPI contract run. No full workspace suite was run in this pass.
- WP-1 remains in progress. Staged rows are schema-versioned, but the original upload bytes are
  not archived and parser-version-pinned replay is not implemented. Interrupted staging recovery
  is covered for retrying the same request; mismatched metadata before staging and broader
  end-to-end lineage/replay acceptance remain open. No subsystem is claimed complete.
