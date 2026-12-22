-- NIRAPAD migration 0013: session CSRF, step-up and MFA state; TOTP enrolment confirmation.
-- Session roles are read from user_roles on every request, so privilege changes apply at once.

ALTER TABLE sessions
    ADD COLUMN IF NOT EXISTS csrf_token   TEXT,
    ADD COLUMN IF NOT EXISTS step_up_at   TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS mfa_verified BOOLEAN NOT NULL DEFAULT false;

ALTER TABLE totp_secrets
    ADD COLUMN IF NOT EXISTS confirmed BOOLEAN NOT NULL DEFAULT false;

CREATE INDEX IF NOT EXISTS login_attempts_failed_idx
    ON login_attempts (account_key, attempted_at DESC) WHERE success = false;
