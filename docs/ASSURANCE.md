# Assurance and release gates (Stage 9)

## Closed by code (this build)

- [x] Unit/integration tests recorded in BUILD-LOG
- [x] Shadow-boundary tests pass
- [x] Audit chain verify + tamper detection
- [x] Route policy has no dispatch paths
- [x] Decision records DEC-001–012 present
- [x] OPEN-EXTERNAL.md lists items that stay open
- [x] SECURITY-REVIEW.md has no open critical/high except EXT-*

## Must be closed by humans / external process

- [ ] EXT-001 Penetration test
- [ ] EXT-002 Device passkey matrix
- [ ] EXT-003 Legal / DPIA
- [ ] EXT-004 Data licences
- [ ] EXT-005 Ground-truth events for validation
- [ ] EXT-007 Owner names on DEC-003/004
- [ ] Restore drill measured RTO (runbook)
- [ ] Production deploy health checks from clean state

## Phase 0 operating rule

The platform never dispatches an alert by any path until the owner explicitly
exits Phase 0 after the above gates and a written decision.
