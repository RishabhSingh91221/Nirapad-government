#!/usr/bin/env bash
# Encrypted pg_dump custom format with checksum and a machine-readable manifest.
set -euo pipefail
umask 077
: "${DATABASE_URL:?DATABASE_URL required}"
: "${BACKUP_PASSPHRASE:?BACKUP_PASSPHRASE required}"

STAMP="${BACKUP_STAMP:-$(date -u +%Y%m%dT%H%M%SZ)}"
[[ "$STAMP" =~ ^[0-9A-Za-z._-]{1,64}$ ]] || {
  echo "invalid backup stamp" >&2
  exit 2
}
OUT_DIR="${BACKUP_DIR:-./backups}"
OUT="${OUT_DIR}/nirapad-${STAMP}.dump.gpg"
MANIFEST="${OUT}.manifest.json"
CHECKSUM="${OUT}.sha256"

mkdir -p "$OUT_DIR"
if [[ -e "$OUT" || -e "$MANIFEST" || -e "$CHECKSUM" ]]; then
  echo "backup output already exists: $OUT" >&2
  exit 2
fi

TMP="${OUT}.part.$$"
TMP_MANIFEST="${MANIFEST}.part.$$"
TMP_CHECKSUM="${CHECKSUM}.part.$$"
COMMITTED=0
cleanup() {
  rm -f "$TMP" "$TMP_MANIFEST" "$TMP_CHECKSUM"
  if [[ "$COMMITTED" != 1 ]]; then
    rm -f "$OUT" "$MANIFEST" "$CHECKSUM"
  fi
}
trap cleanup EXIT
pg_dump --format=custom --no-owner --no-privileges "$DATABASE_URL" |
  gpg --batch --yes --pinentry-mode loopback --passphrase-fd 3 --symmetric --cipher-algo AES256 --output "$TMP" 3<<<"$BACKUP_PASSPHRASE"

DIGEST=$(sha256sum "$TMP" | awk '{print $1}')
printf '%s  %s\n' "$DIGEST" "$(basename "$OUT")" >"$TMP_CHECKSUM"
python3 - "$TMP_MANIFEST" "$OUT" "$DIGEST" "$STAMP" <<'PY'
import json
import os
import sys

manifest_path, backup_path, digest, stamp = sys.argv[1:]
manifest = {
    "format": "nirapad-postgres-backup/v1",
    "created_at": stamp,
    "file": os.path.basename(backup_path),
    "sha256": digest,
    "encryption": "OpenPGP-AES256",
    "checksum_algorithm": "SHA-256",
    "database_format": "pg_custom",
}
with open(manifest_path, "x", encoding="utf-8") as handle:
    json.dump(manifest, handle, sort_keys=True)
    handle.write("\n")
PY

mv "$TMP" "$OUT"
mv "$TMP_CHECKSUM" "$CHECKSUM"
mv "$TMP_MANIFEST" "$MANIFEST"
COMMITTED=1
trap - EXIT
echo "wrote $OUT"
echo "wrote $CHECKSUM"
echo "wrote $MANIFEST"
