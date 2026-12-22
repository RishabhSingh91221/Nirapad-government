-- Versioned schemas, immutable lineage and a separately mutable active-version pointer.
ALTER TABLE upload_sessions
    ADD COLUMN IF NOT EXISTS staged_schema_version INT NOT NULL DEFAULT 1;

ALTER TABLE dataset_versions
    ADD COLUMN IF NOT EXISTS schema_version INT NOT NULL DEFAULT 1;

CREATE TABLE IF NOT EXISTS dataset_schema_registry (
    dataset_code     TEXT NOT NULL,
    schema_version   INT NOT NULL CHECK (schema_version > 0),
    definition       JSONB NOT NULL,
    registered_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (dataset_code, schema_version)
);

INSERT INTO dataset_schema_registry (dataset_code, schema_version, definition)
VALUES
    ('water_level_readings', 1,
     '{"columns":[{"name":"unit_code","required":true,"type":"text"},{"name":"observed_on","required":true,"type":"date"},{"name":"level_m","required":true,"type":"number","min":0,"max":200}]}'),
    ('geo_boundaries', 1,
     '{"columns":[{"name":"unit_code","required":true,"type":"text"},{"name":"geometry_type","required":true,"type":"text"},{"name":"geometry","required":true,"type":"text"}]}')
ON CONFLICT (dataset_code, schema_version) DO NOTHING;

CREATE UNIQUE INDEX IF NOT EXISTS dataset_versions_id_dataset_idx
    ON dataset_versions (id, dataset_id);

CREATE TABLE IF NOT EXISTS dataset_version_lineage (
    output_version_id BIGINT NOT NULL REFERENCES dataset_versions(id) ON DELETE RESTRICT,
    input_version_id  BIGINT NOT NULL REFERENCES dataset_versions(id) ON DELETE RESTRICT,
    PRIMARY KEY (output_version_id, input_version_id),
    CHECK (output_version_id <> input_version_id)
);

CREATE TABLE IF NOT EXISTS dataset_active_versions (
    dataset_id        BIGINT PRIMARY KEY REFERENCES datasets(id) ON DELETE RESTRICT,
    active_version_id BIGINT,
    status            TEXT NOT NULL CHECK (status IN ('active', 'withdrawn')),
    changed_by        BIGINT NOT NULL REFERENCES users(id),
    changed_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    reason            TEXT NOT NULL CHECK (length(btrim(reason)) BETWEEN 3 AND 1000),
    CHECK ((status = 'active' AND active_version_id IS NOT NULL)
        OR (status = 'withdrawn' AND active_version_id IS NULL)),
    FOREIGN KEY (active_version_id, dataset_id)
        REFERENCES dataset_versions (id, dataset_id) ON DELETE RESTRICT
);

CREATE TABLE IF NOT EXISTS dataset_active_version_events (
    id                BIGSERIAL PRIMARY KEY,
    dataset_id        BIGINT NOT NULL REFERENCES datasets(id) ON DELETE RESTRICT,
    previous_version_id BIGINT,
    next_version_id   BIGINT,
    action            TEXT NOT NULL CHECK (action IN ('publish', 'rollback', 'withdraw')),
    reason            TEXT NOT NULL CHECK (length(btrim(reason)) BETWEEN 3 AND 1000),
    changed_by        BIGINT NOT NULL REFERENCES users(id),
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (previous_version_id IS DISTINCT FROM next_version_id),
    FOREIGN KEY (previous_version_id, dataset_id)
        REFERENCES dataset_versions (id, dataset_id) ON DELETE RESTRICT,
    FOREIGN KEY (next_version_id, dataset_id)
        REFERENCES dataset_versions (id, dataset_id) ON DELETE RESTRICT
);

INSERT INTO dataset_active_versions
    (dataset_id, active_version_id, status, changed_by, changed_at, reason)
SELECT DISTINCT ON (version.dataset_id)
       version.dataset_id, version.id, 'active', version.published_by, version.published_at,
       'active version established by migration 0040'
  FROM dataset_versions version
 ORDER BY version.dataset_id, version.version_no DESC
ON CONFLICT (dataset_id) DO NOTHING;

INSERT INTO dataset_active_version_events
    (dataset_id, previous_version_id, next_version_id, action, reason, changed_by, created_at)
SELECT active.dataset_id, NULL, active.active_version_id, 'publish',
       'active version established by migration 0040', active.changed_by, active.changed_at
  FROM dataset_active_versions active
 WHERE NOT EXISTS (
       SELECT 1
         FROM dataset_active_version_events event
        WHERE event.dataset_id = active.dataset_id
          AND event.next_version_id = active.active_version_id
          AND event.reason = 'active version established by migration 0040'
 );

DROP TRIGGER IF EXISTS dataset_schema_registry_append_only ON dataset_schema_registry;
CREATE TRIGGER dataset_schema_registry_append_only
    BEFORE UPDATE OR DELETE ON dataset_schema_registry
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

DROP TRIGGER IF EXISTS dataset_version_lineage_append_only ON dataset_version_lineage;
CREATE TRIGGER dataset_version_lineage_append_only
    BEFORE UPDATE OR DELETE ON dataset_version_lineage
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

DROP TRIGGER IF EXISTS dataset_active_version_events_append_only ON dataset_active_version_events;
CREATE TRIGGER dataset_active_version_events_append_only
    BEFORE UPDATE OR DELETE ON dataset_active_version_events
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

REVOKE INSERT, UPDATE, DELETE ON dataset_schema_registry FROM nirapad_app;
GRANT SELECT ON dataset_schema_registry TO nirapad_app;
REVOKE UPDATE, DELETE ON dataset_version_lineage FROM nirapad_app;
GRANT SELECT, INSERT ON dataset_version_lineage TO nirapad_app;
REVOKE DELETE ON dataset_active_versions FROM nirapad_app;
GRANT SELECT, INSERT, UPDATE ON dataset_active_versions TO nirapad_app;
REVOKE UPDATE, DELETE ON dataset_active_version_events FROM nirapad_app;
GRANT SELECT, INSERT ON dataset_active_version_events TO nirapad_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO nirapad_app;
