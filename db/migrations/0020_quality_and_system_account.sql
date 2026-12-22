-- NIRAPAD migration 0020: quality reports for the publication gate (GUNAVATTA, spec 6.4) and
-- the system account that scheduled jobs act as. Reports are append-only.

CREATE TABLE IF NOT EXISTS quality_reports (
    id                 BIGSERIAL PRIMARY KEY,
    upload_id          BIGINT NOT NULL REFERENCES upload_sessions(id),
    score              DOUBLE PRECISION NOT NULL CHECK (score >= 0 AND score <= 1),
    blocks_publish     BOOLEAN NOT NULL,
    exception_recorded BOOLEAN NOT NULL,
    findings           JSONB NOT NULL,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS quality_reports_upload_idx ON quality_reports (upload_id, id);

CREATE TRIGGER quality_reports_append_only
    BEFORE UPDATE OR DELETE ON quality_reports
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

-- The system account cannot log in (no password, inactive) and cannot be erased. Scheduled
-- jobs record their actions against it, because every record needs an accountable user.
INSERT INTO users (email, password_hash, display_name, is_active)
VALUES ('system@nirapad.invalid', '', 'Scheduled jobs (system)', false)
ON CONFLICT (email) DO NOTHING;
