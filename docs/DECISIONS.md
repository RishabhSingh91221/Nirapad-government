# NIRAPAD Decision Records

Each decision is recorded with an owner and a date before the work it governs begins.

| ID | Decision | Adopted position | Owner | Date | Rationale |
|----|----------|------------------|-------|------|-----------|
| DEC-001 | Stack | Rust server; shared Rust mobile core; Kotlin Android; Swift iOS; TypeScript React web; Python pipelines; SQL migrations | Build owner | 2026-12-21 | Owner decision for this build |
| DEC-002 | Architecture style | Modular monolith in one Rust workspace, plus one worker binary | Build owner | 2026-12-21 | Single deployable unit; clear module boundaries via outbox |
| DEC-003 | Existing server | Replaced by the Rust server. Behaviour parity tested against architecture rules, not prior code | Build owner | 2026-12-21 | Measured need: prior implementation incomplete and not aligned with Phase 0 shadow boundary |
| DEC-004 | Native apps vs PWA | Native Android and iOS for Field and Citizen; web Control Centre for administration | Build owner | 2026-12-21 | Offline field work and passkey platform authenticators require native; Control Centre is administrative |
| DEC-005 | Database | PostgreSQL 16 with PostGIS; numbered SQL migrations; least-privilege runtime role | Build owner | 2026-12-21 | Spatial queries; free-tier Neon available |
| DEC-006 | Audit | Append-only, hash-linked, length-prefixed canonical encoding, advisory-locked writes, signed checkpoints to off-host sink | Build owner | 2026-12-21 | Tamper evidence required for governance |
| DEC-007 | Identity | Argon2id passwords; TOTP for privileged roles; WebAuthn passkeys; step-up for sensitive actions | Build owner | 2026-12-21 | Strong authentication without paid IdP |
| DEC-008 | Processing | Transactional outbox; leased claims with SKIP LOCKED; heartbeats; bounded retries with jitter; dead letters | Build owner | 2026-12-21 | Durable cross-module effects without distributed transactions |
| DEC-009 | Maps | MapLibre with locally hosted or independently licensed tiles / PMTiles packages | Build owner | 2026-12-21 | No paid map service dependency |
| DEC-010 | Localisation | English and Hindi for every user-facing string; CI fails on key mismatch | Build owner | 2026-12-21 | Target users in India |
| DEC-011 | Deployment | Self-hosted or free-tier (Render + Neon + R2); container + systemd or Render blueprint; restore drill required | Build owner | 2026-12-21 | No paid service required for build/test/demo |
| DEC-012 | Phase 0 enforcement | Shadow boundary enforced in API policy, domain, worker, database and deployment; no dispatch credentials exist | Build owner | 2026-12-21 | Operating rule until human approval path is proven |
| DEC-013 | M1 step-up classification | Require a fresh, action-bound, single-use passkey assertion for the explicit high-impact route matrix; drafts and routine submissions remain role/MFA guarded. Reject future-dated assertions and consume proof atomically. | Build owner | 2026-12-22 | Avoids implicit security defaults while preserving usable routine workflows; matrix and freshness semantics are tested |

DEC-003 and DEC-004 are the two places this stack may depart from any earlier written architecture. Both carry explicit owner confirmation above.

## 2026-12-22: WP-00 decisions

- Toolchain for verification is Rust 1.100.1 from conda-forge. The workspace declares rust-version 1.75, but a locked dependency needs edition2024, so the declared MSRV is not currently accurate. Owner decision: either raise rust-version to a version that supports the lockfile, or pin dependencies to edition2021-compatible releases. Default until decided: keep the lockfile and treat the current stable toolchain as the minimum for CI.
- Test-only lint relaxation: unwrap_used and expect_used are denied in non-test builds of nirapad-domain only. This follows docs convention ("allowed only in tests and startup code").
- ParikshaService and validate_candidate now take a Counts struct instead of four loose integers. Purely a signature change; no rule changed.
- M1: routes in `M1_STEP_UP_ACTIONS` are the high-impact set and must use a proof bound to that exact route, no older than 300 seconds, not future-dated, and consumed by a compare-and-update so concurrent requests cannot reuse it. Unlisted routes remain explicitly classified by their `PolicyEntry`; missing policy entries remain denied. Draft proposals do not apply until an M1-protected approval/publication action.
