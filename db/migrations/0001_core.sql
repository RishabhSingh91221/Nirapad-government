-- NIRAPAD migration 0001: identity, roles, scope, geography, datasets, index, alerts, outbox, audit
-- Applied in order. Never edit after application.

CREATE EXTENSION IF NOT EXISTS postgis;
CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- Runtime role is created separately (0003). Tables owned by migrator.

CREATE TABLE IF NOT EXISTS users (
    id              BIGSERIAL PRIMARY KEY,
    email           TEXT NOT NULL UNIQUE,
    password_hash   TEXT NOT NULL,
    display_name    TEXT NOT NULL DEFAULT '',
    is_active       BOOLEAN NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS user_roles (
    user_id     BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role        TEXT NOT NULL,
    PRIMARY KEY (user_id, role)
);

CREATE TABLE IF NOT EXISTS sessions (
    id              BIGSERIAL PRIMARY KEY,
    user_id         BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash      TEXT NOT NULL UNIQUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at      TIMESTAMPTZ NOT NULL,
    revoked_at      TIMESTAMPTZ,
    user_agent      TEXT,
    client_addr     TEXT
);

CREATE INDEX IF NOT EXISTS sessions_user_id_idx ON sessions(user_id);
CREATE INDEX IF NOT EXISTS sessions_token_hash_idx ON sessions(token_hash);

CREATE TABLE IF NOT EXISTS geo_units (
    id              BIGSERIAL PRIMARY KEY,
    code            TEXT NOT NULL UNIQUE,
    name_en         TEXT NOT NULL,
    name_hi         TEXT NOT NULL DEFAULT '',
    level           TEXT NOT NULL, -- state, district, block, village, ward
    parent_id       BIGINT REFERENCES geo_units(id),
    valid_from      DATE NOT NULL DEFAULT DATE '1970-01-01',
    valid_to        DATE, -- NULL = open-ended
    geom            geometry(MultiPolygon, 4326),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS geo_units_parent_idx ON geo_units(parent_id);

CREATE TABLE IF NOT EXISTS scope_assignments (
    id              BIGSERIAL PRIMARY KEY,
    user_id         BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    unit_id         BIGINT NOT NULL REFERENCES geo_units(id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (user_id, unit_id)
);

CREATE TABLE IF NOT EXISTS datasets (
    id              BIGSERIAL PRIMARY KEY,
    code            TEXT NOT NULL UNIQUE,
    title           TEXT NOT NULL,
    classification  TEXT NOT NULL DEFAULT 'internal',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS index_versions (
    id              BIGSERIAL PRIMARY KEY,
    version         BIGINT NOT NULL UNIQUE,
    weights_json    JSONB NOT NULL,
    status          TEXT NOT NULL DEFAULT 'proposed', -- proposed, approved, superseded
    proposed_by     BIGINT REFERENCES users(id),
    approved_by     BIGINT REFERENCES users(id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    approved_at     TIMESTAMPTZ
);

CREATE TABLE IF NOT EXISTS alert_drafts (
    id              BIGSERIAL PRIMARY KEY,
    unit_id         BIGINT NOT NULL REFERENCES geo_units(id),
    level           TEXT NOT NULL, -- WATCH, WARNING, EMERGENCY
    state           TEXT NOT NULL DEFAULT 'draft',
    requester_id    BIGINT NOT NULL REFERENCES users(id),
    reason          TEXT NOT NULL DEFAULT '',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS alert_approvals (
    id              BIGSERIAL PRIMARY KEY,
    alert_id        BIGINT NOT NULL REFERENCES alert_drafts(id),
    approver_id     BIGINT NOT NULL REFERENCES users(id),
    decision        TEXT NOT NULL, -- approve, reject
    reason          TEXT NOT NULL DEFAULT '',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (alert_id, approver_id)
);

CREATE TABLE IF NOT EXISTS outbox_events (
    id              BIGSERIAL PRIMARY KEY,
    topic           TEXT NOT NULL,
    payload         JSONB NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    available_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    attempts        INT NOT NULL DEFAULT 0,
    lease_owner     TEXT,
    lease_expires   TIMESTAMPTZ,
    completed_at    TIMESTAMPTZ,
    dead_lettered_at TIMESTAMPTZ,
    last_error      TEXT
);

CREATE INDEX IF NOT EXISTS outbox_claim_idx
    ON outbox_events (available_at)
    WHERE completed_at IS NULL AND dead_lettered_at IS NULL;

CREATE TABLE IF NOT EXISTS audit_events (
    id              BIGSERIAL PRIMARY KEY,
    seq             BIGINT NOT NULL UNIQUE,
    prev_hash       TEXT NOT NULL,
    actor           TEXT NOT NULL,
    action          TEXT NOT NULL,
    detail          TEXT NOT NULL,
    correlation_id  TEXT NOT NULL,
    occurred_at     TIMESTAMPTZ NOT NULL,
    row_hash        TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS audit_events_seq_idx ON audit_events(seq);

-- Append-only enforcement for audit
CREATE OR REPLACE FUNCTION refuse_audit_mutation() RETURNS trigger AS $$
BEGIN
    RAISE EXCEPTION 'audit_events is append-only';
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS audit_events_no_update ON audit_events;
CREATE TRIGGER audit_events_no_update
    BEFORE UPDATE OR DELETE ON audit_events
    FOR EACH ROW EXECUTE FUNCTION refuse_audit_mutation();
