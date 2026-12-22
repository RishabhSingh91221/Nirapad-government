-- NIRAPAD migration 0036: Public Citizen data projections.
-- These tables are the only public citizen publication source. Internal alerts and recommendations
-- remain excluded. Public writes require a separately governed approval workflow.

CREATE TABLE IF NOT EXISTS public_advisories (
    id BIGSERIAL PRIMARY KEY,
    source_alert_id BIGINT REFERENCES alert_drafts(id),
    unit_id BIGINT NOT NULL REFERENCES geo_units(id),
    level TEXT NOT NULL CHECK (level IN ('WATCH','WARNING','EMERGENCY')),
    title_en TEXT NOT NULL,
    title_hi TEXT NOT NULL,
    body_en TEXT NOT NULL,
    body_hi TEXT NOT NULL,
    issuing_authority TEXT NOT NULL,
    issued_at BIGINT NOT NULL,
    valid_from BIGINT NOT NULL,
    valid_until BIGINT NOT NULL,
    source_versions JSONB NOT NULL DEFAULT '[]'::jsonb,
    approved_by BIGINT[] NOT NULL,
    withdrawn_at BIGINT,
    CHECK (valid_until >= valid_from),
    CHECK (issued_at >= 0)
);

CREATE INDEX IF NOT EXISTS public_advisories_live_idx
    ON public_advisories (unit_id, valid_until)
    WHERE withdrawn_at IS NULL;

CREATE TABLE IF NOT EXISTS public_services (
    id BIGSERIAL PRIMARY KEY,
    unit_id BIGINT REFERENCES geo_units(id),
    name_en TEXT NOT NULL,
    name_hi TEXT NOT NULL,
    category TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('available','limited','closed','unknown')),
    hours TEXT NOT NULL DEFAULT '',
    eligibility_caveat TEXT NOT NULL DEFAULT '',
    source_version TEXT NOT NULL,
    updated_at BIGINT NOT NULL,
    withdrawn_at BIGINT
);

CREATE INDEX IF NOT EXISTS public_services_category_idx
    ON public_services (category, status)
    WHERE withdrawn_at IS NULL;
