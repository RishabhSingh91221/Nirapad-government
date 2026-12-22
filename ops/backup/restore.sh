#!/usr/bin/env bash
# Restore into empty database; verify audit chain afterwards.
set -euo pipefail
: "${DATABASE_URL:?DATABASE_URL required}"
: "${BACKUP_PASSPHRASE:?BACKUP_PASSPHRASE required}"
: "${BACKUP_FILE:?BACKUP_FILE required}"
gpg --batch --yes --passphrase "$BACKUP_PASSPHRASE" -d "$BACKUP_FILE" | pg_restore --clean --if-exists -d "$DATABASE_URL"
echo "restore complete; run: nirapad-audit-verify (or POST /v1/audit/verify)"
