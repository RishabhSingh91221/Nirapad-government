-- Citizen recommendations, clusters, moderation

CREATE TABLE IF NOT EXISTS recommendations (
    id              BIGSERIAL PRIMARY KEY,
    user_id         BIGINT NOT NULL REFERENCES users(id),
    unit_id         BIGINT NOT NULL REFERENCES geo_units(id),
    category        TEXT NOT NULL,
    body            TEXT NOT NULL,
    day             INT NOT NULL,
    review_priority BOOLEAN NOT NULL DEFAULT FALSE,
    decision        TEXT, -- accepted, rejected
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS recommendations_unit_cat_day_idx
    ON recommendations (unit_id, category, day);

CREATE TABLE IF NOT EXISTS recommendation_clusters (
    id              BIGSERIAL PRIMARY KEY,
    unit_id         BIGINT NOT NULL,
    category        TEXT NOT NULL,
    day_center      INT NOT NULL,
    size            INT NOT NULL DEFAULT 0,
    flagged         BOOLEAN NOT NULL DEFAULT FALSE
);
