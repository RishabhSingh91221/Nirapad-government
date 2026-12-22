-- NIRAPAD migration 0025: kill switch and scoped stops (v8 3.16 and 10.2; v7 gap G33).
-- Rules live in crates/domain/src/killswitch.rs. A stop is never deleted. Only its lift fields
-- may change, once. Engagement and lifting are refused for the same person (checked by the rules and
-- by the CHECK below).

CREATE TABLE IF NOT EXISTS kill_stops (
    id               BIGINT PRIMARY KEY,
    scope_kind       TEXT NOT NULL CHECK (scope_kind IN ('global', 'component', 'dataset', 'unit', 'device')),
    scope_component  TEXT,
    scope_id         BIGINT,
    reason           TEXT NOT NULL CHECK (length(btrim(reason)) > 0),
    engaged_by       BIGINT NOT NULL REFERENCES users(id),
    engaged_at       BIGINT NOT NULL,
    lifted_by        BIGINT REFERENCES users(id),
    lifted_at        BIGINT,
    CHECK ((scope_kind = 'component') = (scope_component IS NOT NULL)),
    CHECK ((scope_kind IN ('dataset', 'unit', 'device')) = (scope_id IS NOT NULL)),
    CHECK (scope_kind <> 'global' OR (scope_component IS NULL AND scope_id IS NULL)),
    CHECK ((lifted_by IS NULL) = (lifted_at IS NULL)),
    CHECK (lifted_by IS NULL OR lifted_by <> engaged_by)
);

CREATE OR REPLACE FUNCTION guard_kill_stop() RETURNS trigger AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'kill stops are never deleted';
    END IF;
    IF OLD.lifted_at IS NOT NULL THEN
        RAISE EXCEPTION 'a lifted kill stop is final';
    END IF;
    IF (NEW.id, NEW.scope_kind, NEW.scope_component, NEW.scope_id, NEW.reason, NEW.engaged_by, NEW.engaged_at)
       IS DISTINCT FROM
       (OLD.id, OLD.scope_kind, OLD.scope_component, OLD.scope_id, OLD.reason, OLD.engaged_by, OLD.engaged_at) THEN
        RAISE EXCEPTION 'only the lift fields of a kill stop may change';
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS kill_stops_guard ON kill_stops;
CREATE TRIGGER kill_stops_guard
    BEFORE UPDATE OR DELETE ON kill_stops
    FOR EACH ROW EXECUTE FUNCTION guard_kill_stop();
