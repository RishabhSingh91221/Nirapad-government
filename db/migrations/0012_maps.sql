-- NAKSHA map packages

CREATE TABLE IF NOT EXISTS map_packages (
    id              BIGSERIAL PRIMARY KEY,
    package_id      TEXT NOT NULL UNIQUE,
    district_code   TEXT NOT NULL,
    manifest_json   JSONB NOT NULL,
    content_sha256  TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'ready',
    built_at        TIMESTAMPTZ NOT NULL,
    expires_at      TIMESTAMPTZ NOT NULL,
    published_at    TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS map_packages_district_idx ON map_packages(district_code);
CREATE INDEX IF NOT EXISTS map_packages_sha_idx ON map_packages(content_sha256);
