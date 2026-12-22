-- NIRAPAD migration 0021: break-glass access with dual control (spec section 11, decision D10).
-- A super-administrator requests access with a reason. A different administrator approves it
-- with a passkey step-up. The grant lasts one hour. Every use under a grant is recorded in an
-- append-only table.

CREATE TABLE IF NOT EXISTS break_glass_requests (
    id           BIGSERIAL PRIMARY KEY,
    requested_by BIGINT NOT NULL REFERENCES users(id),
    reason       TEXT NOT NULL CHECK (char_length(reason) BETWEEN 10 AND 1000),
    status       TEXT NOT NULL CHECK (status IN ('pending', 'approved')),
    requested_at BIGINT NOT NULL,
    approved_by  BIGINT REFERENCES users(id),
    approved_at  BIGINT,
    active_until BIGINT,
    CHECK (approved_by IS NULL OR approved_by <> requested_by),
    CHECK ((status = 'approved') = (approved_by IS NOT NULL))
);

CREATE TABLE IF NOT EXISTS break_glass_uses (
    id          BIGSERIAL PRIMARY KEY,
    grant_id    BIGINT NOT NULL REFERENCES break_glass_requests(id),
    account_id  BIGINT NOT NULL REFERENCES users(id),
    method      TEXT NOT NULL,
    path        TEXT NOT NULL,
    used_at     BIGINT NOT NULL
);

CREATE TRIGGER break_glass_uses_append_only
    BEFORE UPDATE OR DELETE ON break_glass_uses
    FOR EACH ROW EXECUTE FUNCTION refuse_append_only_change();
