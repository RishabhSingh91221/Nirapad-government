# Rotate secrets

Order: generate new → dual-write if needed → cut over → revoke old.

| Secret | Location | Steps |
|--------|----------|-------|
| SESSION_SIGNING_KEY | Render / server.env | Generate 32+ bytes; deploy; invalidate sessions |
| AUDIT_CHECKPOINT_SECRET | Render / server.env | Generate; next checkpoint uses new key; keep old for verify window |
| DATABASE_URL password | Neon / Postgres | ALTER ROLE; update secret; restart api+worker |
| S3/R2 keys | Cloudflare | Create new key scoped to prefix; update; delete old |

Never log secret values. Record rotation date in SECURITY-REVIEW.md.
