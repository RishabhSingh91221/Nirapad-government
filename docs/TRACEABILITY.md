# Requirement → code → test → evidence

| Requirement | Code path | Test | Evidence |
|-------------|-----------|------|----------|
| Composite index ≥4 coverage, no renorm | crates/domain/src/index.rs | domain index tests | BUILD-LOG Stage 0 |
| Two-person approval | domain/approval + alerts service | emergency_needs_two | Stage 3 |
| Hazard hysteresis | domain/hazard + hazard service | held/dropped | Stage 3 |
| No alert dispatch | alert states + shadow_boundary | 4 boundary tests | Stage 4 |
| Argon2id passwords | identity/password.rs | round_trip | Stage 1 |
| Ingest restricted refused | ingest/publish | restricted_refused | Stage 2 |
| Outbox lease/retry | outbox/* | claim_complete | Stage 2 |
| Map package checksum/expiry | maps/package.rs | build_and_verify | Stage 5 |
| Citizen flag @10 | citizen/service | submit_and_flag_at_10 | Stage 7 |
| Offline sync batch | shared/core | queue_and_batch | Stage 7 |
| i18n key parity | i18n + web i18n | check-i18n | Stage 7 |
| Shadow banner | http::shadow_banner + web | boundary + UI | Stage 4–6 |
