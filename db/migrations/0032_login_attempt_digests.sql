-- NIRAPAD migration 0032: sign-in attempts store a keyed digest of the account key, not the
-- address (review defect L9). Rows written before this migration hold plaintext addresses.
-- Sign-in limits look back 15 minutes, so those rows are only useful for a short window and
-- are removed here rather than converted. The audit ledger is a separate table and is not touched.

DELETE FROM login_attempts;

COMMENT ON COLUMN login_attempts.account_key IS
    'HMAC-SHA256 digest of the normalised account key (keyed by LOGIN_LIMIT_KEY), never the email';
