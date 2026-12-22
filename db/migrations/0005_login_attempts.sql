-- NIRAPAD migration 0005: login_attempts for rate limiting

CREATE TABLE IF NOT EXISTS login_attempts (
    id              BIGSERIAL PRIMARY KEY,
    account_key     TEXT NOT NULL, -- email or user id string
    client_addr     TEXT NOT NULL DEFAULT '',
    success         BOOLEAN NOT NULL,
    attempted_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS login_attempts_account_time_idx
    ON login_attempts (account_key, attempted_at DESC);

CREATE INDEX IF NOT EXISTS login_attempts_addr_time_idx
    ON login_attempts (client_addr, attempted_at DESC);
