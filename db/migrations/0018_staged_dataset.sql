-- The dataset an upload was validated against. Publication must match it.
ALTER TABLE upload_sessions ADD COLUMN IF NOT EXISTS staged_dataset_code TEXT;
