#!/usr/bin/env bash
# Restore a verified encrypted backup to a clean or explicitly reset PostgreSQL database.
set -euo pipefail
umask 077
: "${DATABASE_URL:?DATABASE_URL required}"
: "${BACKUP_PASSPHRASE:?BACKUP_PASSPHRASE required}"
: "${BACKUP_FILE:?BACKUP_FILE required}"
: "${RESTORE_ALLOW_CLEAN:?RESTORE_ALLOW_CLEAN=true is required because restore replaces database objects}"
[[ "$RESTORE_ALLOW_CLEAN" == "true" ]] || {
  echo "RESTORE_ALLOW_CLEAN must be true" >&2
  exit 2
}

[[ -f "$BACKUP_FILE" ]] || { echo "backup file not found: $BACKUP_FILE" >&2; exit 2; }

EXPECTED="${BACKUP_SHA256:-}"
if [[ -z "$EXPECTED" && -f "${BACKUP_FILE}.sha256" ]]; then
  EXPECTED=$(awk '{print $1}' "${BACKUP_FILE}.sha256")
fi
if [[ ! "$EXPECTED" =~ ^[[:xdigit:]]{64}$ ]]; then
  echo "a valid SHA-256 checksum is required" >&2
  exit 3
fi
ACTUAL=$(sha256sum "$BACKUP_FILE" | awk '{print $1}')
if [[ "${ACTUAL,,}" != "${EXPECTED,,}" ]]; then
  echo "backup checksum mismatch: expected $EXPECTED, got $ACTUAL" >&2
  exit 3
fi

DECRYPTED="${BACKUP_FILE}.restored.dump.$$"
if [[ -e "$DECRYPTED" ]]; then
  echo "refusing to overwrite decrypted restore staging file: $DECRYPTED" >&2
  exit 2
fi
trap 'rm -f "$DECRYPTED"' EXIT
gpg --batch --yes --pinentry-mode loopback --passphrase-fd 3 --decrypt --output "$DECRYPTED" "$BACKUP_FILE" 3<<<"$BACKUP_PASSPHRASE"

pg_restore --clean --if-exists --exit-on-error --no-owner --no-privileges --dbname "$DATABASE_URL" "$DECRYPTED"

if [[ -n "${MIGRATION_DATABASE_URL:-}" ]]; then
  MIGRATE_BIN="${MIGRATE_BIN:-/app/migrate}"
  if [[ ! -x "$MIGRATE_BIN" ]]; then
    echo "migration executable not found: $MIGRATE_BIN" >&2
    exit 4
  fi
  MIGRATION_DATABASE_URL="$MIGRATION_DATABASE_URL" "$MIGRATE_BIN"
fi

if [[ -n "${HEALTH_URL:-}" ]]; then
  curl --fail --silent --show-error --retry 10 --retry-delay 2 --retry-all-errors "$HEALTH_URL"
fi
if [[ -n "${AUDIT_VERIFY_BIN:-}" ]]; then
  "$AUDIT_VERIFY_BIN"
fi

echo "restore complete"
