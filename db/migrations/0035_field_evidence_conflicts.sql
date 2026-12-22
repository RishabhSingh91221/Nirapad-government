-- NIRAPAD migration 0035: Field evidence metadata and explicit conflict resolution.

CREATE TABLE IF NOT EXISTS field_evidence (
    id BIGSERIAL PRIMARY KEY,
    task_id BIGINT REFERENCES field_tasks(id),
    observation_id BIGINT REFERENCES field_observations(id),
    device_id BIGINT NOT NULL REFERENCES mobile_devices(id),
    uploader_id BIGINT NOT NULL REFERENCES users(id),
    content_type TEXT NOT NULL CHECK (content_type IN ('image/jpeg','image/png')),
    byte_size BIGINT NOT NULL CHECK (byte_size > 0 AND byte_size <= 5242880),
    content_sha256 TEXT NOT NULL CHECK (content_sha256 ~ '^[0-9a-f]{64}$'),
    capture_time BIGINT NOT NULL,
    latitude DOUBLE PRECISION,
    longitude DOUBLE PRECISION,
    accuracy_m DOUBLE PRECISION CHECK (accuracy_m IS NULL OR accuracy_m >= 0),
    original_retained BOOLEAN NOT NULL DEFAULT TRUE,
    storage_key TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS field_evidence_task_idx ON field_evidence(task_id);
CREATE INDEX IF NOT EXISTS field_evidence_observation_idx ON field_evidence(observation_id);

CREATE OR REPLACE FUNCTION refuse_field_evidence_mutation() RETURNS trigger AS $$
BEGIN
    RAISE EXCEPTION 'field_evidence is append-only';
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS field_evidence_no_update ON field_evidence;
CREATE TRIGGER field_evidence_no_update
    BEFORE UPDATE OR DELETE ON field_evidence
    FOR EACH ROW EXECUTE FUNCTION refuse_field_evidence_mutation();
