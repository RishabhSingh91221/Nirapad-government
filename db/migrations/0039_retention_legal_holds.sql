-- NIRAPAD migration 0039: retention policies and audit legal holds.

CREATE TABLE IF NOT EXISTS data_retention_policies (
    id BIGSERIAL PRIMARY KEY,
    data_class TEXT NOT NULL CHECK (data_class IN ('public','internal','restricted','sensitive')),
    retention_days BIGINT NOT NULL CHECK (retention_days > 0),
    purpose TEXT NOT NULL CHECK (char_length(purpose) BETWEEN 3 AND 512),
    approved_by BIGINT NOT NULL REFERENCES users(id),
    effective_at BIGINT NOT NULL,
    expires_at BIGINT,
    withdrawn_at BIGINT,
    CHECK (expires_at IS NULL OR expires_at > effective_at),
    CHECK (withdrawn_at IS NULL OR withdrawn_at >= effective_at)
);

CREATE UNIQUE INDEX IF NOT EXISTS retention_one_active_per_class
    ON data_retention_policies(data_class)
    WHERE withdrawn_at IS NULL;

CREATE TABLE IF NOT EXISTS audit_legal_holds (
    id BIGSERIAL PRIMARY KEY,
    matter TEXT NOT NULL CHECK (char_length(matter) BETWEEN 3 AND 256),
    from_seq BIGINT NOT NULL CHECK (from_seq > 0),
    to_seq BIGINT NOT NULL CHECK (to_seq >= from_seq),
    reason TEXT NOT NULL CHECK (char_length(reason) BETWEEN 3 AND 1000),
    placed_by BIGINT NOT NULL REFERENCES users(id),
    placed_at BIGINT NOT NULL,
    released_by BIGINT REFERENCES users(id),
    released_at BIGINT,
    CHECK (released_at IS NULL OR released_at >= placed_at)
);

CREATE INDEX IF NOT EXISTS audit_legal_holds_active_idx
    ON audit_legal_holds(to_seq) WHERE released_at IS NULL;
