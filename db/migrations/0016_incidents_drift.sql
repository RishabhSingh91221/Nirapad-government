-- NIRAPAD migration 0016: incidents (spec section 11) and configuration drift
-- baselines and checks (spec sections 3 and 11).
-- Timelines and drift checks are append-only: UPDATE and DELETE are refused by trigger.

CREATE TABLE IF NOT EXISTS incidents (
    id               BIGSERIAL PRIMARY KEY,
    title            TEXT NOT NULL,
    severity         TEXT NOT NULL CHECK (severity IN ('low', 'medium', 'high', 'critical')),
    status           TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'contained', 'closed')),
    owner_id         BIGINT NOT NULL REFERENCES users(id),
    opened_by        BIGINT NOT NULL REFERENCES users(id),
    containment      TEXT,
    closure_evidence TEXT,
    closed_by        BIGINT REFERENCES users(id),
    opened_at        BIGINT NOT NULL,
    closed_at        BIGINT,
    CHECK (status = 'open' OR containment IS NOT NULL),
    CHECK (status <> 'closed' OR (closure_evidence IS NOT NULL AND closed_by IS NOT NULL AND closed_at IS NOT NULL))
);

CREATE TABLE IF NOT EXISTS incident_events (
    id          BIGSERIAL PRIMARY KEY,
    incident_id BIGINT NOT NULL REFERENCES incidents(id),
    actor_id    BIGINT NOT NULL REFERENCES users(id),
    kind        TEXT NOT NULL,
    note        TEXT NOT NULL,
    at          BIGINT NOT NULL
);

-- Entries hold SHA-256 fingerprints of configuration values, never the values themselves.
CREATE TABLE IF NOT EXISTS config_baselines (
    id           BIGSERIAL PRIMARY KEY,
    environment  TEXT NOT NULL,
    entries      JSONB NOT NULL,
    status       TEXT NOT NULL CHECK (status IN ('proposed', 'approved', 'superseded')),
    proposed_by  BIGINT NOT NULL REFERENCES users(id),
    proposed_at  BIGINT NOT NULL,
    approved_by  BIGINT REFERENCES users(id),
    approved_at  BIGINT,
    CHECK (approved_by IS NULL OR approved_by <> proposed_by),
    CHECK ((status = 'proposed') = (approved_by IS NULL))
);

CREATE UNIQUE INDEX IF NOT EXISTS config_baselines_one_approved
    ON config_baselines (environment) WHERE status = 'approved';

CREATE TABLE IF NOT EXISTS drift_checks (
    id           BIGSERIAL PRIMARY KEY,
    environment  TEXT NOT NULL,
    baseline_id  BIGINT NOT NULL REFERENCES config_baselines(id),
    ok           BOOLEAN NOT NULL,
    findings     JSONB NOT NULL,
    incident_id  BIGINT REFERENCES incidents(id),
    checked_by   BIGINT NOT NULL REFERENCES users(id),
    checked_at   BIGINT NOT NULL
);

CREATE OR REPLACE FUNCTION refuse_append_only_change() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'table % is append-only', TG_TABLE_NAME;
END;
$$;

CREATE TRIGGER incident_events_append_only
    BEFORE UPDATE OR DELETE ON incident_events
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

CREATE TRIGGER drift_checks_append_only
    BEFORE UPDATE OR DELETE ON drift_checks
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();
