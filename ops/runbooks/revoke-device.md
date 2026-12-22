# Revoke device

1. Identify `mobile_devices.id` or `device_uuid`.
2. Set `revoked_at = now()`, `is_active = false`.
3. Revoke related sessions for that user if compromise suspected.
4. Verify device cannot sync (`POST /v1/sync/observations` → 401/403).
5. Record in audit log (`device.revoked`).
