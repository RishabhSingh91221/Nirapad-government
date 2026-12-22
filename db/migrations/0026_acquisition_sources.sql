-- NIRAPAD migration 0026: acquisition source registry and health (v8 ingest; rules in
-- crates/domain/src/source.rs). Outcomes are an append-only log. The source row carries the
-- derived state and is the only row that changes.

CREATE TABLE IF NOT EXISTS acquisition_sources (
    id                    BIGSERIAL PRIMARY KEY,
    code                  TEXT NOT NULL UNIQUE CHECK (code ~ '^[a-z0-9_]{3,64}$'),
    kind                  TEXT NOT NULL CHECK (kind IN ('file_drop', 'api_pull', 'sensor_feed', 'manual')),
    stale_after_secs      BIGINT NOT NULL CHECK (stale_after_secs BETWEEN 60 AND 31536000),
    consecutive_failures  INT NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
    last_success_at       BIGINT,
    last_report_at        BIGINT,
    registered_by         BIGINT NOT NULL REFERENCES users(id),
    registered_at         BIGINT NOT NULL
);

CREATE TABLE IF NOT EXISTS acquisition_outcomes (
    id           BIGSERIAL PRIMARY KEY,
    source_id    BIGINT NOT NULL REFERENCES acquisition_sources(id),
    outcome      TEXT NOT NULL CHECK (outcome IN ('success', 'failure')),
    reported_at  BIGINT NOT NULL,
    detail       TEXT NOT NULL DEFAULT '' CHECK (length(detail) <= 500),
    reported_by  BIGINT NOT NULL REFERENCES users(id)
);

DROP TRIGGER IF EXISTS acquisition_outcomes_append_only ON acquisition_outcomes;
CREATE TRIGGER acquisition_outcomes_append_only
    BEFORE UPDATE OR DELETE ON acquisition_outcomes
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

GRANT SELECT, INSERT, UPDATE ON acquisition_sources TO nirapad_app;
GRANT SELECT, INSERT ON acquisition_outcomes TO nirapad_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO nirapad_app;
