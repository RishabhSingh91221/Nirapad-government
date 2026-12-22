-- NIRAPAD migration 0027: ontology terms, dataset dependencies, and a valid-time window on dataset
-- versions (v8 shared services; rules in crates/domain/src/ontology.rs, dependency.rs and
-- temporal.rs). Terms and edges are never edited or removed; a wrong term is superseded by a new
-- code. Zones are the fixed-offset zones listed in temporal.rs.

CREATE TABLE IF NOT EXISTS ontology_terms (
    code             TEXT PRIMARY KEY CHECK (code ~ '^[a-z][a-z0-9_]{1,63}$'),
    label            TEXT NOT NULL CHECK (length(btrim(label)) BETWEEN 1 AND 200),
    parent_code      TEXT REFERENCES ontology_terms(code),
    required_fields  TEXT[] NOT NULL DEFAULT '{}',
    created_by       BIGINT NOT NULL REFERENCES users(id),
    created_at       BIGINT NOT NULL,
    CHECK (parent_code IS NULL OR parent_code <> code)
);

CREATE TABLE IF NOT EXISTS dataset_dependencies (
    upstream_code    TEXT NOT NULL,
    downstream_code  TEXT NOT NULL,
    created_by       BIGINT NOT NULL REFERENCES users(id),
    created_at       BIGINT NOT NULL,
    PRIMARY KEY (upstream_code, downstream_code),
    CHECK (upstream_code <> downstream_code)
);

ALTER TABLE dataset_versions
    ADD COLUMN IF NOT EXISTS valid_from BIGINT,
    ADD COLUMN IF NOT EXISTS valid_to   BIGINT,
    ADD COLUMN IF NOT EXISTS zone       TEXT;

ALTER TABLE dataset_versions DROP CONSTRAINT IF EXISTS dataset_versions_valid_window;
ALTER TABLE dataset_versions ADD CONSTRAINT dataset_versions_valid_window CHECK (
    (valid_from IS NULL AND valid_to IS NULL AND zone IS NULL)
    OR (valid_from IS NOT NULL AND zone IN ('UTC', 'Asia/Kolkata', 'Asia/Dhaka', 'Asia/Kathmandu', 'Asia/Colombo')
        AND (valid_to IS NULL OR valid_to > valid_from))
);

REVOKE UPDATE, DELETE ON ontology_terms FROM nirapad_app;
REVOKE UPDATE, DELETE ON dataset_dependencies FROM nirapad_app;
GRANT SELECT, INSERT ON ontology_terms TO nirapad_app;
GRANT SELECT, INSERT ON dataset_dependencies TO nirapad_app;
