-- NIRAPAD migration 0022: passkey recovery for accounts that lost their device (spec 4.4).
-- An administrator other than the account holder issues a single-use token (passkey step-up).
-- The holder redeems it with their password. Redemption revokes the account's passkeys and
-- sessions. It never creates a session: TOTP is still required, and privileged actions still
-- need a new passkey, so recovery gives no password-only route to privileged access.

CREATE TABLE IF NOT EXISTS passkey_recoveries (
    id           BIGSERIAL PRIMARY KEY,
    account_id   BIGINT NOT NULL REFERENCES users(id),
    issued_by    BIGINT NOT NULL REFERENCES users(id),
    token_hash   TEXT NOT NULL UNIQUE,
    issued_at    BIGINT NOT NULL,
    expires_at   BIGINT NOT NULL,
    redeemed_at  BIGINT,
    CHECK (issued_by <> account_id),
    CHECK (expires_at > issued_at),
    CHECK (redeemed_at IS NULL OR redeemed_at >= issued_at)
);
