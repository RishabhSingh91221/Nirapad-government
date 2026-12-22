# Verify audit chain

```sh
# Against live DB (tool reads events in order)
cargo run -p nirapad-audit-verifier -- --smoke
# Or POST /v1/audit/verify as auditor/admin
```

Exit codes: 0 valid, 1 invalid (first_invalid printed), 2 usage/parse error.
On failure: freeze writes if possible, preserve DB snapshot, follow incident procedure.
