-- NIRAPAD migration 0037: reproducible scientific execution manifests and spatial analytics inputs.

CREATE TABLE IF NOT EXISTS scientific_runs (
    id BIGSERIAL PRIMARY KEY,
    subsystem TEXT NOT NULL,
    code_version TEXT NOT NULL,
    input_dataset_versions JSONB NOT NULL DEFAULT '[]'::jsonb,
    boundary_version TEXT NOT NULL,
    parameter_set JSONB NOT NULL,
    manifest_sha256 TEXT NOT NULL CHECK (manifest_sha256 ~ '^[0-9a-f]{64}$'),
    output_sha256 TEXT,
    status TEXT NOT NULL CHECK (status IN ('planned','running','succeeded','failed','cancelled')),
    uncertainty JSONB,
    limitation TEXT NOT NULL DEFAULT '',
    created_by BIGINT NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at TIMESTAMPTZ
);

CREATE TABLE IF NOT EXISTS road_edges (
    id BIGSERIAL PRIMARY KEY,
    from_node BIGINT NOT NULL,
    to_node BIGINT NOT NULL,
    cost_seconds DOUBLE PRECISION NOT NULL CHECK (cost_seconds >= 0 AND cost_seconds < 31536000),
    directed BOOLEAN NOT NULL DEFAULT FALSE,
    source_version TEXT NOT NULL,
    valid_from BIGINT,
    valid_until BIGINT,
    CHECK (valid_until IS NULL OR valid_until >= valid_from)
);

CREATE TABLE IF NOT EXISTS air_quality_samples (
    id BIGSERIAL PRIMARY KEY,
    unit_id BIGINT REFERENCES geo_units(id),
    longitude DOUBLE PRECISION NOT NULL CHECK (longitude >= -180 AND longitude <= 180),
    latitude DOUBLE PRECISION NOT NULL CHECK (latitude >= -90 AND latitude <= 90),
    pollutant TEXT NOT NULL,
    value DOUBLE PRECISION NOT NULL,
    observed_at_unix BIGINT NOT NULL,
    source_version TEXT NOT NULL,
    quality TEXT NOT NULL CHECK (quality IN ('valid','suspect','missing'))
);
