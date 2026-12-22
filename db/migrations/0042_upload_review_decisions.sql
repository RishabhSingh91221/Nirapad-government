CREATE TABLE IF NOT EXISTS upload_review_decisions (
    id          BIGSERIAL PRIMARY KEY,
    upload_id   BIGINT NOT NULL REFERENCES upload_sessions(id) ON DELETE RESTRICT,
    decision    TEXT NOT NULL CHECK (decision IN ('approved', 'rejected')),
    reason      TEXT NOT NULL CHECK (length(btrim(reason)) BETWEEN 3 AND 1000),
    reviewed_by BIGINT NOT NULL REFERENCES users(id),
    reviewed_at BIGINT NOT NULL
);

CREATE INDEX IF NOT EXISTS upload_review_decisions_latest_idx
    ON upload_review_decisions (upload_id, id DESC);

CREATE OR REPLACE FUNCTION refuse_upload_self_review() RETURNS trigger AS $$
DECLARE upload_owner BIGINT;
BEGIN
    SELECT uploader_id INTO upload_owner
      FROM upload_sessions WHERE id = NEW.upload_id;
    IF upload_owner = NEW.reviewed_by THEN
        RAISE EXCEPTION 'upload owner cannot review their own upload';
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER upload_review_decisions_independent_reviewer
    BEFORE INSERT ON upload_review_decisions
    FOR EACH ROW EXECUTE FUNCTION refuse_upload_self_review();

CREATE TRIGGER upload_review_decisions_append_only
    BEFORE UPDATE OR DELETE ON upload_review_decisions
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

REVOKE UPDATE, DELETE ON upload_review_decisions FROM nirapad_app;
GRANT SELECT, INSERT ON upload_review_decisions TO nirapad_app;
GRANT USAGE, SELECT ON SEQUENCE upload_review_decisions_id_seq TO nirapad_app;
