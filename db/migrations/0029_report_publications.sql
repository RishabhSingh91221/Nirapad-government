-- NIRAPAD migration 0029: PRATIVEDAN publications (small-cell suppression snapshots).
-- A publication is a fixed record of one dataset version after suppression: the counts that may be
-- shown, the hidden cells, and the caveat lines. It is append-only: a corrected figure is a new
-- publication, never an edit. Nothing is dispatched from it (Phase 0 shadow mode).

CREATE TABLE IF NOT EXISTS report_publications (
    id                        BIGSERIAL PRIMARY KEY,
    dataset_code              TEXT NOT NULL CHECK (char_length(dataset_code) BETWEEN 1 AND 64),
    version_no                INTEGER NOT NULL CHECK (version_no >= 1),
    threshold                 INTEGER NOT NULL CHECK (threshold BETWEEN 0 AND 1000),
    classification            TEXT NOT NULL CHECK (classification IN ('public', 'internal')),
    coverage_unit_id          BIGINT REFERENCES geo_units(id),
    primary_suppressed        INTEGER NOT NULL CHECK (primary_suppressed >= 0),
    complementary_suppressed  INTEGER NOT NULL CHECK (complementary_suppressed >= 0),
    caveat_lines              JSONB NOT NULL CHECK (jsonb_typeof(caveat_lines) = 'array'),
    features                  JSONB NOT NULL CHECK (jsonb_typeof(features) = 'array'),
    created_by                BIGINT NOT NULL REFERENCES users(id),
    created_at                TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TRIGGER report_publications_append_only
    BEFORE UPDATE OR DELETE ON report_publications
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

GRANT SELECT, INSERT ON report_publications TO nirapad_app;
GRANT USAGE, SELECT ON SEQUENCE report_publications_id_seq TO nirapad_app;
