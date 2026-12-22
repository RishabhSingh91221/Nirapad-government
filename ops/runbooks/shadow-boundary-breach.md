# Shadow-boundary breach response

If any path can dispatch alerts (SMS, email, push, webhook, public post):

1. **Contain**: disable worker and API; revoke dispatch credentials if any exist (there should be none).
2. **Confirm**: run `cargo test -p nirapad-server --test shadow_boundary`; scan routes for dispatch tokens.
3. **Eradicate**: remove route/handler/credential; add regression test.
4. **Communicate**: notify owner; log incident with timeline.
5. **Verify**: redeploy; boundary tests green; no credentials in env for SMS/push gateways.
