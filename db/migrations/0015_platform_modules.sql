-- NIRAPAD migration 0015: supporting tables for ingest counts, approval invariants,
-- jobs, storage, media, feature flags, consent and erasure, drift/backup checks and
-- quality exceptions. Forward-only; never edit after application.

-- Ingest: the row count is stored at staging time so publish can check it.
ALTER TABLE upload_sessions ADD COLUMN IF NOT EXISTS row_count INT NOT NULL DEFAULT 0;

-- At most one approved global hazard threshold set and one approved index version at a time.
CREATE UNIQUE INDEX IF NOT EXISTS hazard_thresholds_one_approved
    ON hazard_thresholds (status) WHERE status = 'approved' AND unit_id IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS index_versions_one_approved
    ON index_versions (status) WHERE status = 'approved';

-- Jobs: one row per job name and scheduled slot, so a slot is enqueued once.
CREATE TABLE IF NOT EXISTS scheduled_jobs (
    id              BIGSERIAL PRIMARY KEY,
    job_name        TEXT NOT NULL,
    slot_at         TIMESTAMPTZ NOT NULL,
    outbox_event_id BIGINT REFERENCES outbox_events(id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (job_name, slot_at)
);

-- Storage metadata for objects written through the storage trait (local or R2).
CREATE TABLE IF NOT EXISTS stored_objects (
    id              BIGSERIAL PRIMARY KEY,
    storage_key     TEXT NOT NULL UNIQUE,
    content_type    TEXT NOT NULL,
    byte_size       BIGINT NOT NULL,
    content_sha256  TEXT NOT NULL,
    uploader_id     BIGINT REFERENCES users(id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Feature flags. The CHECK refuses any flag whose name suggests dispatch.
CREATE TABLE IF NOT EXISTS feature_flags (
    flag_key        TEXT PRIMARY KEY
        CHECK (flag_key ~ '^[a-z][a-z0-9_]*$' AND flag_key !~ '(dispatch|sms|push|webhook|send)'),
    enabled         BOOLEAN NOT NULL DEFAULT FALSE,
    updated_by      BIGINT REFERENCES users(id),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Consent and erasure. Erasure is recorded; personal fields are blanked by the erasure job.
CREATE TABLE IF NOT EXISTS consent_records (
    id              BIGSERIAL PRIMARY KEY,
    user_id         BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    purpose         TEXT NOT NULL,
    granted         BOOLEAN NOT NULL,
    recorded_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS consent_records_user_idx ON consent_records(user_id, purpose);

CREATE TABLE IF NOT EXISTS erasure_requests (
    id              BIGSERIAL PRIMARY KEY,
    user_id         BIGINT NOT NULL REFERENCES users(id),
    requested_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at    TIMESTAMPTZ,
    UNIQUE (user_id)
);

-- Drift and backup checks (checks only; no live backups are taken here).
CREATE TABLE IF NOT EXISTS config_fingerprints (
    name            TEXT PRIMARY KEY,
    sha256          TEXT NOT NULL,
    recorded_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS backup_checks (
    id              BIGSERIAL PRIMARY KEY,
    file_name       TEXT NOT NULL,
    expected_sha256 TEXT NOT NULL,
    actual_sha256   TEXT NOT NULL,
    ok              BOOLEAN NOT NULL,
    checked_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Quality gate: a publication below threshold needs a second person's recorded exception.
CREATE TABLE IF NOT EXISTS quality_exceptions (
    id              BIGSERIAL PRIMARY KEY,
    subject_ref     TEXT NOT NULL,
    score           DOUBLE PRECISION NOT NULL,
    threshold       DOUBLE PRECISION NOT NULL,
    requested_by    BIGINT NOT NULL REFERENCES users(id),
    approved_by     BIGINT NOT NULL REFERENCES users(id),
    reason          TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (requested_by <> approved_by)
);

-- Field observations: idempotent sync. A client_id can be stored once per device.
-- (field_observations already has UNIQUE (device_id, client_id) from migration 0002.)
