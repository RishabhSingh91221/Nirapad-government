-- NIRAPAD migration 0033: periodic access reviews (PEHCHAAN-KAVACH, v8 3.2).
-- Rules live in crates/domain/src/access_review.rs. A review is decided once; the decision
-- and its timestamp are written together. Grants reviewed here are kept in access_review_grants.
-- Times are Unix seconds, as elsewhere in the schema.

CREATE TABLE IF NOT EXISTS access_reviews (
    id           BIGSERIAL PRIMARY KEY,
    cycle_due_at BIGINT NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS access_review_items (
    id           BIGSERIAL PRIMARY KEY,
    review_id    BIGINT NOT NULL REFERENCES access_reviews(id),
    subject_id   BIGINT NOT NULL REFERENCES users(id),
    role         TEXT NOT NULL,
    scope        TEXT NOT NULL,
    reviewer_id  BIGINT NOT NULL REFERENCES users(id),
    due_at       BIGINT NOT NULL,
    decision     TEXT CHECK (decision IN ('keep', 'revoke')),
    decided_at   BIGINT,
    CHECK (reviewer_id <> subject_id),
    CHECK ((decision IS NULL) = (decided_at IS NULL))
);

CREATE INDEX IF NOT EXISTS access_review_items_open
    ON access_review_items (review_id) WHERE decision IS NULL;
