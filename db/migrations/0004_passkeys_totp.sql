-- NIRAPAD migration 0004: passkeys, challenges, TOTP replay protection

CREATE TABLE IF NOT EXISTS passkeys (
    id              BIGSERIAL PRIMARY KEY,
    user_id         BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    credential_id   TEXT NOT NULL UNIQUE,
    public_key      BYTEA NOT NULL,
    sign_count      BIGINT NOT NULL DEFAULT 0,
    transports      TEXT[] NOT NULL DEFAULT '{}',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at    TIMESTAMPTZ,
    revoked_at      TIMESTAMPTZ
);

CREATE TABLE IF NOT EXISTS webauthn_challenges (
    id              BIGSERIAL PRIMARY KEY,
    user_id         BIGINT REFERENCES users(id) ON DELETE CASCADE,
    challenge       TEXT NOT NULL UNIQUE,
    purpose         TEXT NOT NULL, -- register, authenticate, stepup
    action_id       TEXT, -- bound action for step-up
    expires_at      TIMESTAMPTZ NOT NULL,
    consumed_at     TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS totp_secrets (
    user_id         BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    secret_encrypted BYTEA NOT NULL,
    enrolled_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_counter BIGINT NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS totp_used_counters (
    user_id         BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    counter         BIGINT NOT NULL,
    used_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, counter)
);
