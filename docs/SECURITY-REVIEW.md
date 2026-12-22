# Security review findings log

| ID | Finding | Severity | Status | Notes |
|----|---------|----------|--------|-------|
| SR-001 | Password hashing uses Argon2id (DEC-007) | info | closed | Verified in tests |
| SR-002 | Phase 0: no dispatch routes/credentials | high | closed | shadow_boundary tests |
| SR-003 | Audit append-only + chain verify | high | closed | domain + store tests |
| SR-004 | Route policy completeness | medium | closed | policy table tests |
| SR-005 | Independent pen test | critical | **open** | EXT-001 |
| SR-006 | Secrets in env only; env.example has no values | medium | closed | ops/env.example |
| SR-007 | Runtime DB role least privilege | medium | closed | migration 0003 |
| SR-008 | Physical passkey matrix | high | **open** | EXT-002 |

Release rule: no open critical or high **except** those listed as external (EXT-*).
