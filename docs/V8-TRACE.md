# Trace of NIRAPAD Final Complete System Architecture v8.0 against the code

Measured on 2026-12-22 against the repository after reply 2, part 1 and the kill switch rules.
v8.0 is a functional-completion blueprint. Section 15 defines "complete" for a subsystem as every
mandatory dimension met (scope, inputs, processing, outputs, workflow, security, reliability,
usability, integration, operations, evidence). Anything less is **Partial**. Nothing below is
marked Complete.

Status words: **Partial** (some rules or code exist, v8 capabilities missing), **Not in code**
(no code found), **Rules only** (pure domain rules exist, no persistence, routes or workers).

## 1. Nineteen subsystems

Sizes are line counts of the matching files, a rough indicator of depth, not a quality score.

| # | Subsystem (v8 sec.) | Code found | Size (lines) | Status | Largest v8 gaps |
|---|---|---|---|---|---|
| 1 | UDBHAV / UDMC (3.1) | `ingest/*` (csv, jsonl, geojson, inspect, stage, publish), `server/subsystems/udbhav.rs` | ~54 + ingest | Partial | XLSX, Shapefile, GeoPackage, GeoTIFF, NetCDF formats; acquisition scheduling, resumable transfer, source health; lineage graph; schema migration rules |
| 2 | PEHCHAAN-KAVACH (3.2) | `identity/*`, `authz/*`, `http/auth.rs`, passkeys, TOTP, recovery | large | Partial | service identities; access review and dormant-account detection; role-conflict checks; concurrent-session management |
| 3 | LEKHA-KOSH (3.3) | `audit/*`, `audit-core`, `tools/audit-verifier` | medium | Partial | audit search; signed evidence bundle export; retention schedules and legal holds; off-host checkpoint copies; truncation tests |
| 4 | GRAM-MITRA (3.4) | `sync/*`, `http/sync.rs`, `apps/android/field`, `apps/ios/Field` (source only) | medium server | Partial | assignments and task management; schema-generated forms; supervisor workflows; device lifecycle and remote wipe request; app not compiled |
<!-- Reply 2 update: server task assignment, conflict and evidence routes are implemented; Android/iOS task source is present but native builds require external SDK/toolchain access. -->
| 5 | GRAM-SUCHNA (3.5) | `subsystems/gram_suchna.rs` (both crates) | 51 + 42 | Partial | administrative profiles on effective-dated boundaries; facilities and services inventory; small-cell suppression on profiles; correction workflow |
| 6 | VARSHA-DRISHTI (3.6) | `subsystems/varsha_drishti.rs` (both crates) | 58 + 49 | Partial | hydrological context; river gauge quality; hydraulic and inundation analysis; forecasting with lead time; scenario replay |
| 7 | BHUSKHALAN-NIGRANI (3.7) | `subsystems/bhuskhalan.rs` (both crates) | 54 + 53 | Partial | inventory management; conditioning factors; rainfall-duration triggers; runout; historical holdout validation |
| 8 | GAMYA (3.8) | `subsystems/gamya.rs` (both crates) | 48 + 56 | Partial | road network and routing (travel-time) not in code; service areas; equity analysis; scenario analysis |
| 9 | BHUMI-NETRA (3.9) | `subsystems/bhumi_netra.rs` (both crates) | 59 + 62 | Partial | land-cover classification with ontology; change detection with transition matrix; area-adjusted estimates; independent accuracy assessment |
| 10 | SHAHR-SAANS (3.10) | `subsystems/shahr_saans.rs` (both crates) | 56 + 59 | Partial | air-quality spatial interpolation with uncertainty (not in code); urban heat indicators; waterlogging from verified observations |
| 11 | JALVAYU-ANUMAN (3.11) | `subsystems/jalvayu.rs` (both crates) | 57 + 45 | Partial | scenario registry; bias correction and downscaling with validation; ensemble uncertainty propagation; climate indicators |
| 12 | SUCHAKANK (3.12) | `index/*`, `index_store/*`, `domain/index.rs` | medium | Partial (strongest) | eligibility rules with explicit exclusion reasons; normalisation and winsorisation policy; robustness and rank-reversal tests; output caveats |
| 13 | SAVDHAN (3.13) | `hazard/*`, `domain/hazard.rs` | medium | Partial | compound and cascading hazards; threshold governance through change engine (rules only); scheduled evaluation with leases; replay backfill |
| 14 | SANKHNAD (3.14) | `alerts/*`, `domain/alert.rs`, `http/alerts.rs` | medium | Partial | states submitted, reviewed, scheduled, issued, acknowledged, updated, superseded, cancelled; audience targeting; Hindi and English templates; delivery queue in shadow form (no dispatch) |
| 15 | PRATIVEDAN (3.15) | `reports/*`, `subsystems/prativedan.rs` | 66 + reports | Partial | report catalogue; GeoJSON, XLSX, PDF, GeoPackage exports; scheduled reports; publication workflow with redaction; byte-consistency tests |
| 16 | NIYANTRAN (3.16) | `change` and `killswitch` rules (domain, this pass); `drift/*`, `incidents/*`, `breakglass/*`, admin routes | rules + medium | Partial | change engine persistence and routes (G24); kill switch persistence and routes (G33); configuration registry with typed schema and secret references; dependency graph view; maintenance windows |
| 17 | GUNAVATTA (3.17) | `subsystems/gunavatta.rs`, `domain/subsystems/gunavatta.rs`, migration 0020 | 75 + 136 | Partial | rule engine with versioned rules and waivers; spatial checks (topology, containment); temporal checks (late arrivals, future dates); source freshness and eligibility report |
| 18 | PARIKSHA (3.18) | `subsystems/pariksha.rs`, `domain/subsystems/pariksha.rs`, `hazard/replay.rs` | 69 + 138 | Partial | model registry; holdout and leakage checks; calibration; drift monitoring; promotion gate with independent review (partly in alerts/approval rules); model card |
| 19 | NAKSHA (3.19) | `maps/*`, `http/maps.rs`, PMTiles | medium | Partial | vector and raster ingestion and tiling; spatial analysis tools (buffer, overlay, zonal stats); topology and gap/sliver checks; offline package signatures and download resume |

## 2. Shared platform services (v8 section 4)

| Service | Code found | Status |
|---|---|---|
| Geospatial reference | `geo/*`, `domain/geo_hierarchy.rs`, `domain/geometry.rs` (rules, this pass) | Partial: boundary geometry rules only; no CRS registry or transforms |
| Temporal reference | none beyond date handling in domain | Not in code: time zones, valid-time vs ingestion-time semantics not modelled |
| Metadata and ontology | none | Not in code |
| Dependency and orchestration | `jobs/*`, `outbox/*`, `domain/dependency.rs` (rules, this pass) | Partial: outbox and leases built; dependency graph not wired to publish |
| Scientific execution runtime | none | Not in code: pinned environments, resource limits, run manifests |
| Notification transport | `notify` absent | Not in code (mail transport missing, defect M3) |
| Media and evidence | `media/*`, `storage/r2.rs` | Partial: R2 not wired (defect H5); no redacted derivatives |
| Search and catalogue | none | Not in code |
| Privacy service | `privacy/*`, `http/privacy.rs` | Partial: erasure in database; object-store erasure and export missing |
| API and interoperability | `http/*`, `app.rs` routes | Partial: no OpenAPI generation; no GeoJSON/OGC services |

## 3. Control Centre, native apps, security, operations

| Area | Code found | Status |
|---|---|---|
| Control Centre (section 5) | `web/control-centre` (11 pages, 2,864 lines) | Partial: no global search, command palette, universal filter bar, Hindi-complete labels; browser suite not run |
| Native Field app (6.1) | `apps/android/field`, `apps/ios/Field` | Source only; not compiled (iOS cannot be built on Linux) |
| Native Citizen app (6.2) | `apps/android/citizen`, `apps/ios/Citizen` | Source only; not compiled |
| Shared Rust mobile core (6.3) | `shared/core` | Partial: compiles; cross-compile and checksum vectors not recorded |
| Security (section 7) | identity, authz, headers, body limits, audit | Partial: per v7 defect list (H5, M3, M4, L9 open); no SAST or container scan run |
| Operations and observability (section 10) | `health.rs`, structured logs, `ops/*` | Partial: no metrics exporter (G35) |
| Testing (section 11) | 404 Rust tests passing with PostgreSQL | Partial: no mandatory end-to-end journey suite (section 11 list) |

## 4. What this means for the plan

v8 is larger than v7 in breadth. Each of the 19 subsystems needs its full capability list, and
Section 15 forbids calling any of them complete until every dimension, including operations and
evidence, is met. Seven replies cannot close all of that to Complete. The honest target for seven
replies is different:

1. Shared services that every subsystem depends on: temporal reference, metadata and ontology,
   dependency graph wired to publish, notification transport (no dispatch), search and catalogue.
2. Governance wiring that v8 makes mandatory: change engine and kill switch persistence and routes,
   configuration registry, access review, service identities, audit search and evidence bundles.
3. Ingest completeness: XLSX, Shapefile, GeoPackage, GeoTIFF metadata, NetCDF, acquisition
   scheduling and source health, with the v8 validation list.
4. One pass per analytical subsystem, each to "rules, persistence, routes, tests" depth, starting
   with the subsystems that v8 lists as the core chain: UDBHAV, GUNAVATTA, SUCHAKANK, SAVDHAN,
   SANKHNAD, PRATIVEDAN, NAKSHA.
5. Control Centre and API completeness: OpenAPI generation, Hindi parity, global search and
   filters, operations pages.
6. Native apps and shared core, where toolchains exist in the environment.
7. Hardening and an honest status table per v8 section 15.

Whether seven replies is enough is the owner's call. v8 section 15 makes "complete" a high bar, so
the realistic outcome of seven replies is "Partial with named gaps", not "Complete".

## 4. Status table (reply C, item 15)

Each of the 19 subsystems is **Partial** or **Complete**. A Complete row must name the test that
proves it, as `path/from/repo/root.rs::test_fn_name`. The test `crates/server/tests/v8_status.rs`
fails when a Complete row names a file or test function that does not exist, and when a subsystem
row is missing or has any other status word. No row is Complete at the end of reply C.

| # | Subsystem | Status | Proving test |
|---|---|---|---|
| 1 | UDBHAV / UDMC | Partial | none |
| 2 | PEHCHAAN-KAVACH | Partial | none |
| 3 | LEKHA-KOSH | Partial | none |
| 4 | GRAM-MITRA | Partial | none |
| 5 | GRAM-SUCHNA | Partial | none |
| 6 | VARSHA-DRISHTI | Partial | none |
| 7 | BHUSKHALAN-NIGRANI | Partial | none |
| 8 | GAMYA | Partial | none |
| 9 | BHUMI-NETRA | Partial | none |
| 10 | SHAHR-SAANS | Partial | none |
| 11 | JALVAYU-ANUMAN | Partial | none |
| 12 | SUCHAKANK | Partial | none |
| 13 | SAVDHAN | Partial | none |
| 14 | SANKHNAD | Partial | none |
| 15 | PRATIVEDAN | Partial | none |
| 16 | NIYANTRAN | Partial | none |
| 17 | GUNAVATTA | Partial | none |
| 18 | PARIKSHA | Partial | none |
| 19 | NAKSHA | Partial | none |

## 5. Known limitations (reply 7, item 10)

- UDBHAV / UDMC, NetCDF-4 (HDF5): out of scope for this build. A file with the HDF5 signature is
  identified as NetCDF-4 and its metadata is not read. Only NetCDF classic (CDF-1, CDF-2 and CDF-5)
  dimensions and variables are parsed. Inspection returns the format name and no variables for
  NetCDF-4, and such a file is not published as data. Reading HDF5 needs a parser with its own
  security review, which is not in this build. Record the gap against UDBHAV in any v8 coverage claim.
