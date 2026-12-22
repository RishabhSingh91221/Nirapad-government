-- NIRAPAD migration 0034: Field task assignment and supervisor review.

CREATE TABLE IF NOT EXISTS field_tasks (
    id BIGSERIAL PRIMARY KEY,
    unit_id BIGINT NOT NULL REFERENCES geo_units(id),
    assignee_id BIGINT NOT NULL REFERENCES users(id),
    supervisor_id BIGINT NOT NULL REFERENCES users(id),
    title TEXT NOT NULL CHECK (char_length(title) BETWEEN 3 AND 160),
    instructions TEXT NOT NULL DEFAULT '',
    priority TEXT NOT NULL CHECK (priority IN ('low','normal','high','urgent')),
    status TEXT NOT NULL DEFAULT 'assigned'
        CHECK (status IN ('assigned','accepted','draft','submitted','correction_required','completed','cancelled')),
    schema_version BIGINT NOT NULL CHECK (schema_version > 0),
    evidence_required BOOLEAN NOT NULL DEFAULT FALSE,
    due_at BIGINT,
    accepted_at BIGINT,
    submitted_at BIGINT,
    reviewed_at BIGINT,
    review_reason TEXT NOT NULL DEFAULT '',
    created_by BIGINT NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (assignee_id <> supervisor_id)
);

CREATE INDEX IF NOT EXISTS field_tasks_assignee_status_idx
    ON field_tasks (assignee_id, status, due_at);
CREATE INDEX IF NOT EXISTS field_tasks_unit_idx ON field_tasks (unit_id);

CREATE TABLE IF NOT EXISTS field_task_events (
    id BIGSERIAL PRIMARY KEY,
    task_id BIGINT NOT NULL REFERENCES field_tasks(id),
    actor_id BIGINT NOT NULL REFERENCES users(id),
    action TEXT NOT NULL CHECK (char_length(action) BETWEEN 3 AND 40),
    detail JSONB NOT NULL DEFAULT '{}'::jsonb,
    occurred_at BIGINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS field_task_conflicts (
    id BIGSERIAL PRIMARY KEY,
    task_id BIGINT NOT NULL REFERENCES field_tasks(id),
    reporter_id BIGINT NOT NULL REFERENCES users(id),
    local_revision TEXT NOT NULL,
    server_revision TEXT NOT NULL,
    payload JSONB NOT NULL,
    resolution TEXT NOT NULL DEFAULT 'pending'
        CHECK (resolution IN ('pending','keep_local','keep_server','merged')),
    resolved_by BIGINT REFERENCES users(id),
    resolved_at BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (task_id, local_revision)
);
