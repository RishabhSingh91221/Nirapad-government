-- NIRAPAD migration 0019: record which administrator requested each erasure (accountability,
-- spec section 11). Nullable so rows created before this migration stay valid.

ALTER TABLE erasure_requests
    ADD COLUMN IF NOT EXISTS requested_by BIGINT REFERENCES users(id);
