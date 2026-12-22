-- NIRAPAD migration 0028: the runtime role may not change or remove append-only log rows.
-- Migration 0003 granted UPDATE and DELETE on every table, and migrations 0024 to 0026 added
-- their own grants without revoking those. The append-only triggers already refuse the change;
-- this removes the privilege as well, so a trigger that is dropped by mistake is not the only guard.
-- kill_stops keeps UPDATE: a stop is lifted by one controlled UPDATE that the trigger allows.

REVOKE UPDATE, DELETE ON acquisition_outcomes FROM nirapad_app;
REVOKE UPDATE, DELETE ON change_events FROM nirapad_app;
REVOKE DELETE ON kill_stops FROM nirapad_app;
