-- NIRAPAD migration 0038: non-human/service identities.

CREATE TABLE IF NOT EXISTS service_identities (
    id BIGSERIAL PRIMARY KEY,
    name TEXT NOT NULL UNIQUE CHECK (char_length(name) BETWEEN 3 AND 128),
    scope TEXT NOT NULL CHECK (char_length(scope) BETWEEN 1 AND 256),
    credential_sha256 TEXT CHECK (credential_sha256 ~ '^[0-9a-f]{64}$'),
    expires_at BIGINT,
    revoked_at BIGINT,
    owner_id BIGINT NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (expires_at IS NULL OR expires_at > 0),
    CHECK (revoked_at IS NULL OR revoked_at > 0)
);

CREATE INDEX IF NOT EXISTS service_identities_owner_idx ON service_identities(owner_id);
CREATE INDEX IF NOT EXISTS service_identities_active_idx
    ON service_identities(id) WHERE revoked_at IS NULL;
