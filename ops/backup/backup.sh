#!/usr/bin/env bash
# Encrypted pg_dump custom format. Requires DATABASE_URL and BACKUP_PASSPHRASE.
set -euo pipefail
: "${DATABASE_URL:?DATABASE_URL required}"
: "${BACKUP_PASSPHRASE:?BACKUP_PASSPHRASE required}"
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
OUT="${BACKUP_DIR:-./backups}/nirapad-${STAMP}.dump.gpg"
mkdir -p "$(dirname "$OUT")"
pg_dump -Fc "$DATABASE_URL" | gpg --batch --yes --passphrase "$BACKUP_PASSPHRASE" -c -o "$OUT"
echo "wrote $OUT"
