-- NIRAPAD migration 0031: ingestion time on published dataset versions (reply 6, item 6).
-- `known_as_of` is the time the system took the version in (unix seconds). It is separate from
-- the valid time (valid_from, valid_to): a version can be valid for a past period and still be
-- known only from the day it was published. Existing versions take their publication time.

ALTER TABLE dataset_versions ADD COLUMN IF NOT EXISTS known_as_of BIGINT;

UPDATE dataset_versions
   SET known_as_of = extract(epoch FROM published_at)::bigint
 WHERE known_as_of IS NULL;

ALTER TABLE dataset_versions ALTER COLUMN known_as_of SET NOT NULL;
ALTER TABLE dataset_versions ADD CONSTRAINT dataset_versions_known_as_of_positive
    CHECK (known_as_of > 0);
