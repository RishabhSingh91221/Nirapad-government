-- NIRAPAD migration 0030: publication approval (PRATIVEDAN, reply 6, item 1).
-- A publication is created as `draft`. It becomes `published` only through a second approver:
-- a different account from the creator, with a fresh step-up (checked in the route).
-- The events table is append-only. A database trigger also refuses a `published` event that has
-- no draft before it, a second publish, or a publish by the creator, so the rule does not depend
-- on the route alone. Nothing is dispatched from a published publication (Phase 0 shadow mode).

CREATE TABLE IF NOT EXISTS report_publication_events (
    id              BIGSERIAL PRIMARY KEY,
    publication_id  BIGINT NOT NULL REFERENCES report_publications(id),
    status          TEXT NOT NULL CHECK (status IN ('draft', 'published')),
    actor_id        BIGINT NOT NULL REFERENCES users(id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT report_publication_events_once UNIQUE (publication_id, status)
);

-- Every publication that exists before this migration starts as a draft by its creator.
INSERT INTO report_publication_events (publication_id, status, actor_id)
SELECT id, 'draft', created_by FROM report_publications
ON CONFLICT DO NOTHING;

CREATE OR REPLACE FUNCTION report_publication_status_guard() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    creator BIGINT;
BEGIN
    IF NEW.status = 'draft' THEN
        RETURN NEW;
    END IF;
    SELECT created_by INTO creator FROM report_publications WHERE id = NEW.publication_id;
    IF creator IS NULL THEN
        RAISE EXCEPTION 'publication % does not exist', NEW.publication_id;
    END IF;
    IF creator = NEW.actor_id THEN
        RAISE EXCEPTION 'two-person rule: the creator of a publication cannot publish it';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM report_publication_events
         WHERE publication_id = NEW.publication_id AND status = 'draft'
    ) THEN
        RAISE EXCEPTION 'publication % has no draft to publish', NEW.publication_id;
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS report_publication_events_guard ON report_publication_events;
CREATE TRIGGER report_publication_events_guard
    BEFORE INSERT ON report_publication_events
    FOR EACH ROW EXECUTE FUNCTION report_publication_status_guard();

DROP TRIGGER IF EXISTS report_publication_events_append_only ON report_publication_events;
CREATE TRIGGER report_publication_events_append_only
    BEFORE UPDATE OR DELETE ON report_publication_events
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();

GRANT SELECT, INSERT ON report_publication_events TO nirapad_app;
GRANT USAGE, SELECT ON SEQUENCE report_publication_events_id_seq TO nirapad_app;
