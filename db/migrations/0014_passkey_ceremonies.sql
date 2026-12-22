-- NIRAPAD migration 0014: WebAuthn ceremony state and step-up bound to an action.

ALTER TABLE webauthn_challenges
    ADD COLUMN IF NOT EXISTS state_json JSONB;

-- A step-up is valid only for the operation it was granted for (spec §8: bound to the action).
ALTER TABLE sessions
    ADD COLUMN IF NOT EXISTS step_up_action TEXT;

-- Passkeys: the complete credential is kept as JSON (public_key holds the same bytes, for the NOT NULL column).
CREATE INDEX IF NOT EXISTS passkeys_user_idx ON passkeys (user_id);
