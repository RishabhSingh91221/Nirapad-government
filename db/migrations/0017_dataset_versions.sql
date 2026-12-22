-- Immutable published dataset versions and their accepted rows (WP-10).
-- A version is created only by publication; rows are copied from the staged, accepted
-- rows of one upload. Both tables are append-only for the runtime role.

CREATE TABLE IF NOT EXISTS dataset_versions (
    id                BIGSERIAL PRIMARY KEY,
    dataset_id        BIGINT NOT NULL REFERENCES datasets(id),
    version_no        INT NOT NULL CHECK (version_no >= 1),
    upload_id         BIGINT NOT NULL UNIQUE REFERENCES upload_sessions(id),
    classification    TEXT NOT NULL CHECK (classification IN ('public', 'internal', 'restricted', 'sensitive')),
    coverage_unit_id  BIGINT REFERENCES geo_units(id),
    accepted_rows     INT NOT NULL CHECK (accepted_rows >= 1),
    published_by      BIGINT NOT NULL REFERENCES users(id),
    published_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (dataset_id, version_no)
);

CREATE TABLE IF NOT EXISTS dataset_version_rows (
    id          BIGSERIAL PRIMARY KEY,
    version_id  BIGINT NOT NULL REFERENCES dataset_versions(id) ON DELETE RESTRICT,
    row_number  INT NOT NULL CHECK (row_number >= 1),
    payload     JSONB NOT NULL,
    UNIQUE (version_id, row_number)
);

-- Publication is a single transaction; nothing may be edited or removed afterwards.
REVOKE UPDATE, DELETE ON dataset_versions FROM nirapad_app;
REVOKE UPDATE, DELETE ON dataset_version_rows FROM nirapad_app;
GRANT SELECT, INSERT ON dataset_versions TO nirapad_app;
GRANT SELECT, INSERT ON dataset_version_rows TO nirapad_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO nirapad_app;
