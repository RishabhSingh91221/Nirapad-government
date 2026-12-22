CREATE TABLE upload_intake_metadata (
    upload_id       BIGINT PRIMARY KEY REFERENCES upload_sessions(id) ON DELETE RESTRICT,
    dataset_code    TEXT NOT NULL CHECK (length(dataset_code) BETWEEN 1 AND 64),
    schema_version  INT NOT NULL CHECK (schema_version > 0),
    parser_version  TEXT NOT NULL CHECK (length(parser_version) BETWEEN 1 AND 64),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (dataset_code, schema_version)
        REFERENCES dataset_schema_registry(dataset_code, schema_version) ON DELETE RESTRICT
);

CREATE TRIGGER upload_intake_metadata_append_only
    BEFORE UPDATE OR DELETE ON upload_intake_metadata
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

REVOKE UPDATE, DELETE ON upload_intake_metadata FROM nirapad_app;
GRANT SELECT, INSERT ON upload_intake_metadata TO nirapad_app;
