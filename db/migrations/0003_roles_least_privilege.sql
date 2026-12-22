-- NIRAPAD migration 0003: runtime role with only needed grants; no owner role.
-- The application connects as nirapad_app, never as the migration owner.

DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'nirapad_app') THEN
        CREATE ROLE nirapad_app LOGIN;
    END IF;
END
$$;

-- Revoke public defaults
REVOKE ALL ON SCHEMA public FROM PUBLIC;

GRANT USAGE ON SCHEMA public TO nirapad_app;

GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO nirapad_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO nirapad_app;

-- Audit and hazard history: insert + select only (triggers block update/delete)
REVOKE UPDATE, DELETE ON audit_events FROM nirapad_app;
REVOKE UPDATE, DELETE ON hazard_transitions FROM nirapad_app;
GRANT SELECT, INSERT ON audit_events TO nirapad_app;
GRANT SELECT, INSERT ON hazard_transitions TO nirapad_app;

ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO nirapad_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT USAGE, SELECT ON SEQUENCES TO nirapad_app;
