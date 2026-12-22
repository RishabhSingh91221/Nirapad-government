//! Assert response types never contain secret keys.

/// Keys that must never appear in a serialised response.
const FORBIDDEN: &[&str] = &[
    "password",
    "password_hash",
    "secret",
    "token",
    "private_key",
    "totp_secret",
    "session_token",
];

pub fn assert_no_secret_keys(json: &serde_json::Value) -> Result<(), String> {
    walk("", json)
}

fn walk(path: &str, v: &serde_json::Value) -> Result<(), String> {
    match v {
        serde_json::Value::Object(map) => {
            for (k, child) in map {
                let key_lower = k.to_ascii_lowercase();
                for f in FORBIDDEN {
                    if key_lower.contains(f) {
                        return Err(format!("forbidden key '{k}' at {path}"));
                    }
                }
                let next = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                walk(&next, child)?;
            }
        }
        serde_json::Value::Array(arr) => {
            for (i, child) in arr.iter().enumerate() {
                walk(&format!("{path}[{i}]"), child)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn clean_passes() {
        let v = json!({"id": 1, "email": "a@b.c", "roles": ["viewer"]});
        assert!(assert_no_secret_keys(&v).is_ok());
    }

    #[test]
    fn password_hash_refused() {
        let v = json!({"password_hash": "x"});
        assert!(assert_no_secret_keys(&v).is_err());
    }
}
