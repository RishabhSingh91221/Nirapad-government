# Gap measurement against NIRAPAD Final Complete Architecture v7.0

Measured on 2026-12-22 against the repository in the zip, after the fixes recorded in
`docs/BUILD-LOG.md` (section "2026-12-22: baseline repair and pure-rule gaps").

This is a code-level measure. Status words follow the architecture's own vocabulary:
**Built** (code exists and a recorded test covers it), **Partial**, **Not in code**,
**Specified**, **Open (external)**. A row is never counted Built on the strength of a
document alone.

## 1. Method

1. Each architecture row that carries a status (Section 3 feature inventory, Section 25 gap
   register G1 to G48, Section 24 defect register, Section 28 work packages WP-00 to WP-30,
   Section 31 stages A to E) was taken as the unit of gap.
2. Each unit was classified as:
   - **Closed by code**: nothing left to write.
   - **Code gap**: work that can be done in code with the tools in this environment.
   - **External**: needs a person, device, account, legal basis, or live infrastructure.
     These are kept open. They are not "done" by code.
3. Gap = Code gap + External. The 7 replies below divide the Code gap, not the External items.

## 2. Measured totals

| Measure | Total | Built or closed | Code gap | External | Source |
|---|---|---|---|---|---|
| Feature inventory rows (Sec. 3) | 105 | 26 | 76 (Partial 53, Not in code 13, Specified 10) | 3 (72-hour device test, WCAG tester sign-off, pen test) | Sec. 3 |
| Gap register (Sec. 25, G1 to G48) | 48 | 2 (G7, G10) | 39 | 7 (G6, G9, G16, G17, G18, G19, G47) | Sec. 25 |
| Work packages (Sec. 28, WP-00 to WP-30) | 31 | 13 Done | 17 Partial + 1 Not in code = 18 | 0 | Sec. 28 |
| Defects (Sec. 24, open at code level) | 13 | 4 resolved (C1, H2, H4, M6) | 8 (H1, H3, H5, M1, M2, M3, M4, L9) | M5 is an owner decision | Sec. 24 |
| Verification stages (Sec. 31: A 7, B 5, C 18, D 9, E 4) | 43 | 1 (A1) in this pass | 30 | 12 (B3, B4, B5, D4, D5, D6, D7, D8, E1, E2, E3, E4: real infrastructure, devices, or owner decisions) | Sec. 31 |

Counts are rows, not effort. A Partial row can be a few hours or several days of work.

## 3. What this pass closed

| Item | Before | After | Evidence |
|---|---|---|---|
| Workspace compile | Failed with E0603 in `ingest/jsonl.rs` | Builds, all targets | `cargo build --workspace --all-targets` |
| Full test suite | 370 tests, 1 failing (`rename_keeps_one_unit_on_each_side`) | 402 tests, 0 failing | `cargo test --workspace --no-fail-fast` |
| Clippy gate | Failed (MSRV, dead test helpers, constant asserts, unused import) | Exit 0 with `-D warnings` on all targets | `cargo clippy --workspace --all-targets -- -D warnings` |
| Format gate | Not checked | Exit 0 | `cargo fmt --all -- --check` |
| A1 (Sec. 31) | Not run | Run with PostgreSQL 16.16 and PostGIS 3.4 | BUILD-LOG |
| G24 change engine (rules) | Not in code | Pure state machine: `crates/domain/src/change.rs` (9 tests) | Sec. 11.1 |
| G26 dependency graph (rules) | Not in code | Pure graph with cycle refusal and ordered recalculation: `crates/domain/src/dependency.rs` (6 tests) | Sec. 13 |
| G32 boundary geometry (rules) | Not in code | Validity, area, point-in-polygon, overlap screening: `crates/domain/src/geometry.rs` (17 tests) | Sec. 7 |

Important limit: G24, G26 and G32 are **pure rules only**. Their persistence tables, HTTP
routes and worker wiring are not written yet. Under the architecture's status vocabulary
they stay "Not in code" until those are wired and tested end to end.

## 4. Defects found while measuring

- The zip as delivered did not compile. `crates/server/src/ingest/jsonl.rs` imported
  `ColumnSpec` through a private re-export. Fixed by importing from `nirapad_domain::ingest`.
- `crosswalk` rule refused a rename that keeps the same unit identity. The rule is meant for
  splits and merges only. Fixed in `crates/domain/src/geo_hierarchy.rs`.
- `geo_hierarchy::Link::active_on` used `Option::is_none_or`, which is newer than the declared
  MSRV of 1.75. Replaced with an explicit match.
- Two test helpers were dead code (`recovery_pg.rs`, `breakglass_pg.rs`); two constant
  assertions in `jobs/runners.rs` failed the clippy gate; one import in
  `tools/audit-verifier` was unused at top level. All fixed without changing behaviour.
- The geometry module first reported a bowtie as zero-area instead of self-intersecting,
  because the area check ran before the crossing check. Fixed by ordering the checks.

## 5. Plan in seven replies

Each reply ends with: the gates run (fmt, clippy `-D warnings`, full tests with PostgreSQL),
the BUILD-LOG entry, and this file updated. A reply that cannot finish an item says so and
keeps the item at its previous status. Nothing is marked Built without a recorded test.

| Reply | Scope | Items (architecture refs) |
|---|---|---|
| 1 (done) | Baseline repair, measurement, pure rules for change engine, dependency graph, boundary geometry | Sec. 31 A1; G24, G26, G32 rules; defects fixed above |
| 2 | Governance wiring: change-request tables, migration, routes; kill switch and scoped stops; EMERGENCY two-approver on the evaluation path; redaction and demo-data checks | G24 persistence and routes (C1); G33, W8 (C3); G43, defect M2 (A2); defect H1 (A3); H3 and M1 (A4); W4, W5, W6 gates |
| 3 | Geography and ingest: effective-dated geography persistence and scope helper wired to routes; schema engine (types, forms, template and API generation); XLSX, Shapefile and GeoPackage parsers with zip-bomb limits; GeoTIFF metadata; retention classes and purge; erasure across object store | G1, G5, G15 (C5); G2, G10 (C10); G3, C9; G40, C12; G8 truncation tests |
| 4 | Analytics: dataset 14-state lifecycle; processing manifests for index and hazard runs; learned flood model with baseline and promotion gate (rules); travel-time over a road graph; inverse-distance air-quality surface with uncertainty; connector registry and contract re-checks (IMERG, CHIRPS, Sentinel); small-cell suppression on every village output | G27, G48, C15; G29 (C6); G30, G31 (C7); G28 (C8); G45 |
| 5 | Outputs and operations: PDF and XLSX exports with the caveat template; GeoJSON completion; OpenAPI generated from the live route table and a contract job; Prometheus metrics with route labels; mail transport for verification and security notices (no-relay path honest); Hindi server messages; roles auditor, geography administrator, domain administrator, district administrator; offline second-administrator command; off-host anchor write-once store | C11, G12; C13, G34; C14, G35; G36, G14 mail; C18, G42; C17, G11; C16, G38; G44, G8 |
| 6 | Applications and assurance code: token generator to CSS, Android and iOS; i18n parity and count reconciliation (X9, X10, X13); Control Centre tests and Playwright run; accessibility scan job configuration (G41); Android and iOS compile where toolchains exist; cross-compile of shared core where possible; fuzz targets and property tests; k6 thresholds recorded; mobile policy route (WP-16) | WP-16, WP-21, WP-22 to WP-24 code parts; D1, D2, D3 (code parts); G41, G9 (scan config only); Sec. 23 tests |
| 7 | Hardening and completion: A5 to A7 (route count, catalogue counts, audit verifier on a real and an altered chain, both exit codes recorded); container build file, CI jobs (postgres, contracts, tokens, images), cargo-deny and SBOM configuration; final BUILD-LOG; final gap table; remaining external list | Sec. 31 A5, A6, A7; D9; WP-29, WP-30; Sec. 15 supply-chain rows; closing report |

### Left for the owner or infrastructure, not for code

Per the instruction, penetration testing and deployment stay out of scope. Read the list
below as the complete external list, because the architecture names more than those two.

- Penetration test and retest (EXT-001): deployment-adjacent, independent party.
- Deployment to Topology A, restore drill on a real host, recovery times (B3, E1, E2, G47,
  G19): needs a deployed environment.
- Real-device passkey matrix (EXT-002, G17): needs physical devices.
- iOS compilation and iOS tests: need macOS with Xcode. This environment is Linux, so the
  iOS build cannot be recorded here.
- Legal basis, DPIA, breach procedure, data licences, ground-truth events, owner decisions
  D1 to D17 and sign-offs (EXT-003 to EXT-007, B5, D7, D8): need people.
- Accessibility tester sign-off and Hindi review by a person (G9, G41 tester part).
- 72-hour offline test on a declared device profile (G6): needs a device.

## 6. Status of this document

This is the measurement and plan, not a completion claim. Totals above will change after
each reply; the next reply starts by re-running the gates and updating Section 2.

## 7. Progress log

- Reply 1: baseline repair, measurement, pure rules for G24, G26, G32. Gates green (402 tests).
- Reply 2, part 1: defect M2 closed with a store guard and migration 0023 trigger, both tested
  (unit and PostgreSQL). Defect H1 closed with a redaction assertion on confirm and /v1/auth/me.
  Defect H3 checked: no demo seeding found; open until a startup test records it. Gates green
  (404 tests).
- Reply A (close-out of replies 3 to 5): HTTP role and step-up tests for change and kill switch routes (5 tests); PostgreSQL tests for sources, ontology, dependency lock 7102, valid window and zone, shadow notifications (11 tests); HTTP tests for inspect, notifications, catalogue search, publish recalculation order and XLSX end to end (8 tests); XLSX date conversion with style flags and the 1904 limitation (5 domain tests); migration 0028 revokes runtime UPDATE and DELETE on append-only logs. Gates: 509 passed, 0 failed.
- Reply 2 carry-over at that checkpoint: G24 persistence and routes, G33 kill switch and scoped
  stop, H5 media wiring to R2 (needs an object-store test double or endpoint), M3 and G36 mail
  transport, M4 render blueprint check, L9 failed sign-in email hashing. M1 is closed in v8.1
  WP-0 below.

## Counts

Recorded for items A5 and A6 (reply C). The test `crates/server/tests/count_drift.rs` fails if
either number differs from the code. "Catalogue" here means the subsystem catalogue
(`SubsystemRegistry`, reconciled against all 19 v8 status-table entries); route entries are
`ROUTE_POLICY`.

- route_policy_entries: 131
- catalogue_subsystems: 19

- Reply 8 (final code pass): L9 digested account keys; H5 R2 transport wired for production; M3/G36 no-relay mail boundary; M4 render blueprint test; H3 seed test. M1 was undefined at that checkpoint; see the v8.1 WP-0 closeout below. Database suites were not re-run in that pass; see BUILD-LOG reply 8.
- Portfolio correction: added PEHCHAAN-KAVACH, LEKHA-KOSH and GRAM-MITRA to the subsystem registry; `/v1/subsystems` now represents all 19 v8 entries. The catalogue API and Control Centre report field operations separately. The route and catalogue counts remain protected by `count_drift.rs`.
- v8.1 WP-0 closeout supersedes the earlier M1 status above: DEC-013 defines the route matrix,
  freshness window and atomic consumption; focused tests and a clean PostgreSQL/PostGIS workspace
  run pass (619 tests, 0 failures). The M1 code gap is closed. WP-1 data trust is in progress;
  no subsystem is claimed complete.
- WP-1 progress: independent source licensing and upload review, retry for matching staged
  uploads, dataset lifecycle/lineage, and HTTP-level GeoJSON CRS/quarantine checks are implemented
  and covered by focused PostgreSQL/API tests (see BUILD-LOG). Parser-version-pinned replay and
  the remaining interruption/lineage acceptance cases are still open; these changes do not close
  WP-1 or alter the measured architecture totals.
