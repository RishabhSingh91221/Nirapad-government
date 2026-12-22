# Restore drill

1. Provision empty Postgres 16 + PostGIS.
2. `BACKUP_FILE=... BACKUP_PASSPHRASE=... DATABASE_URL=... ./ops/backup/restore.sh`
3. Apply any migrations newer than the dump if needed.
4. Run audit verifier; expect valid chain.
5. Hit `/health/ready`.
6. Record measured recovery time in this file under Results.

## Results
| Date | Operator | RTO measured | Notes |
|------|----------|--------------|-------|
| _pending_ | | | |
