-- NIRAPAD migration 0002: uploads, staging, hazards, mobile devices, observations

CREATE TABLE IF NOT EXISTS upload_sessions (
    id              BIGSERIAL PRIMARY KEY,
    uploader_id     BIGINT NOT NULL REFERENCES users(id),
    filename        TEXT NOT NULL,
    content_sha256  TEXT NOT NULL,
    byte_size       BIGINT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'staged', -- staged, validated, published, rejected
    classification  TEXT NOT NULL DEFAULT 'internal',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    published_at    TIMESTAMPTZ,
    published_by    BIGINT REFERENCES users(id)
);

CREATE UNIQUE INDEX IF NOT EXISTS upload_sessions_sha_idx ON upload_sessions(content_sha256);

CREATE TABLE IF NOT EXISTS staged_rows (
    id              BIGSERIAL PRIMARY KEY,
    upload_id       BIGINT NOT NULL REFERENCES upload_sessions(id) ON DELETE CASCADE,
    row_number      INT NOT NULL,
    payload         JSONB NOT NULL,
    validation_errors JSONB,
    UNIQUE (upload_id, row_number)
);

CREATE TABLE IF NOT EXISTS hazard_thresholds (
    id              BIGSERIAL PRIMARY KEY,
    unit_id         BIGINT REFERENCES geo_units(id), -- NULL = global default
    version         BIGINT NOT NULL,
    watch           DOUBLE PRECISION NOT NULL,
    warning         DOUBLE PRECISION NOT NULL,
    emergency       DOUBLE PRECISION NOT NULL,
    hysteresis      DOUBLE PRECISION NOT NULL DEFAULT 0.0,
    status          TEXT NOT NULL DEFAULT 'proposed',
    proposed_by     BIGINT REFERENCES users(id),
    approved_by     BIGINT REFERENCES users(id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    approved_at     TIMESTAMPTZ
);

CREATE TABLE IF NOT EXISTS hazard_transitions (
    id              BIGSERIAL PRIMARY KEY,
    unit_id         BIGINT NOT NULL REFERENCES geo_units(id),
    from_state      TEXT NOT NULL,
    to_state        TEXT NOT NULL,
    level_m         DOUBLE PRECISION NOT NULL,
    evidence        JSONB NOT NULL DEFAULT '{}',
    evaluated_at    TIMESTAMPTZ NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Append-only hazard history
CREATE OR REPLACE FUNCTION refuse_hazard_mutation() RETURNS trigger AS $$
BEGIN
    RAISE EXCEPTION 'hazard_transitions is append-only';
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS hazard_transitions_no_update ON hazard_transitions;
CREATE TRIGGER hazard_transitions_no_update
    BEFORE UPDATE OR DELETE ON hazard_transitions
    FOR EACH ROW EXECUTE FUNCTION refuse_hazard_mutation();

CREATE TABLE IF NOT EXISTS mobile_devices (
    id              BIGSERIAL PRIMARY KEY,
    user_id         BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    device_uuid     TEXT NOT NULL,
    platform        TEXT NOT NULL, -- android, ios
    app_version     TEXT NOT NULL,
    is_active       BOOLEAN NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_at      TIMESTAMPTZ,
    UNIQUE (user_id, device_uuid)
);

CREATE TABLE IF NOT EXISTS field_observations (
    id              BIGSERIAL PRIMARY KEY,
    device_id       BIGINT NOT NULL REFERENCES mobile_devices(id),
    user_id         BIGINT NOT NULL REFERENCES users(id),
    unit_id         BIGINT NOT NULL REFERENCES geo_units(id),
    client_id       TEXT NOT NULL, -- idempotency key from device
    payload         JSONB NOT NULL,
    checksum        TEXT NOT NULL,
    observed_at     TIMESTAMPTZ NOT NULL,
    received_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (device_id, client_id)
);
