-- License evidence is reviewed per source and purpose; only the latest approved review permits use.
CREATE TABLE IF NOT EXISTS acquisition_source_license_reviews (
    id             BIGSERIAL PRIMARY KEY,
    source_id      BIGINT NOT NULL REFERENCES acquisition_sources(id) ON DELETE RESTRICT,
    dataset_code   TEXT NOT NULL CHECK (dataset_code ~ '^[a-z0-9_]{3,64}$'),
    license_ref    TEXT NOT NULL CHECK (length(btrim(license_ref)) BETWEEN 3 AND 256),
    evidence_ref   TEXT NOT NULL CHECK (length(btrim(evidence_ref)) BETWEEN 3 AND 1000),
    status         TEXT NOT NULL CHECK (status IN ('approved', 'revoked')),
    reviewed_by    BIGINT NOT NULL REFERENCES users(id),
    reviewed_at    BIGINT NOT NULL
);

CREATE INDEX IF NOT EXISTS acquisition_source_license_latest_idx
    ON acquisition_source_license_reviews (source_id, dataset_code, id DESC);

CREATE OR REPLACE FUNCTION refuse_source_self_license_review() RETURNS trigger AS $$
DECLARE source_registrar BIGINT;
BEGIN
    SELECT registered_by INTO source_registrar
      FROM acquisition_sources WHERE id = NEW.source_id;
    IF source_registrar = NEW.reviewed_by THEN
        RAISE EXCEPTION 'source registrar cannot review its own license';
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS acquisition_source_license_independent_review
    ON acquisition_source_license_reviews;
CREATE TRIGGER acquisition_source_license_independent_review
    BEFORE INSERT ON acquisition_source_license_reviews
    FOR EACH ROW EXECUTE FUNCTION refuse_source_self_license_review();

CREATE TRIGGER acquisition_source_license_reviews_append_only
    BEFORE UPDATE OR DELETE ON acquisition_source_license_reviews
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

ALTER TABLE upload_sessions
    ADD COLUMN IF NOT EXISTS source_id BIGINT REFERENCES acquisition_sources(id) ON DELETE RESTRICT;

ALTER TABLE dataset_versions
    ADD COLUMN IF NOT EXISTS source_id BIGINT REFERENCES acquisition_sources(id) ON DELETE RESTRICT,
    ADD COLUMN IF NOT EXISTS license_review_id BIGINT
        REFERENCES acquisition_source_license_reviews(id) ON DELETE RESTRICT;

REVOKE UPDATE, DELETE ON acquisition_source_license_reviews FROM nirapad_app;
GRANT SELECT, INSERT ON acquisition_source_license_reviews TO nirapad_app;
GRANT SELECT, INSERT, UPDATE ON upload_sessions TO nirapad_app;
GRANT SELECT, INSERT ON dataset_versions TO nirapad_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO nirapad_app;
