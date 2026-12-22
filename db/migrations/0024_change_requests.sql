-- NIRAPAD migration 0024: governed change requests (NIYANTRAN change engine; v7 gap G24, v8 3.16).
-- The state machine lives in crates/domain/src/change.rs. These tables hold its persisted form.
-- change_events is append-only: the trigger from migration 0016 refuses UPDATE and DELETE for every role.
-- Times are Unix seconds, as elsewhere in the schema.

CREATE TABLE IF NOT EXISTS change_requests (
    id              BIGSERIAL PRIMARY KEY,
    requester_id    BIGINT NOT NULL REFERENCES users(id),
    risk            TEXT NOT NULL CHECK (risk IN ('low', 'standard', 'high')),
    state           TEXT NOT NULL CHECK (state IN (
                        'proposed', 'approved', 'scheduled', 'applied',
                        'verified', 'rolled_back', 'rejected', 'expired')),
    expires_at      BIGINT NOT NULL,
    scheduled_at    BIGINT,
    last_verify_ok  BOOLEAN,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS change_approvers (
    change_id    BIGINT NOT NULL REFERENCES change_requests(id),
    approver_id  BIGINT NOT NULL REFERENCES users(id),
    approved_at  BIGINT NOT NULL,
    PRIMARY KEY (change_id, approver_id)
);

CREATE TABLE IF NOT EXISTS change_events (
    id          BIGSERIAL PRIMARY KEY,
    change_id   BIGINT NOT NULL REFERENCES change_requests(id),
    state       TEXT NOT NULL,
    actor_id    BIGINT NOT NULL REFERENCES users(id),
    at          BIGINT NOT NULL
);

DROP TRIGGER IF EXISTS change_events_append_only ON change_events;
CREATE TRIGGER change_events_append_only
    BEFORE UPDATE OR DELETE ON change_events
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();
