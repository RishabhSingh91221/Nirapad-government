//! Review defect M4: the Render blueprint must not carry secrets inline, and it must declare
//! every key the production configuration requires. The blueprint is read as text because the
//! workspace has no YAML parser; the format it checks is the one `render.yaml` uses.

use std::collections::BTreeMap;

const SECRET_LIKE: &[&str] = &["_KEY", "SECRET", "PASSWORD", "TOKEN", "DATABASE_URL"];

/// Keys that `Config::from_env` and `main` refuse to run without in production.
const REQUIRED_IN_PRODUCTION: &[&str] = &[
    "DATABASE_URL",
    "MIGRATION_DATABASE_URL",
    "SESSION_SIGNING_KEY",
    "AUDIT_CHECKPOINT_SECRET",
    "TOTP_ENCRYPTION_KEY",
    "LOGIN_LIMIT_KEY",
];

fn blueprint() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../render.yaml");
    std::fs::read_to_string(&path).expect("render.yaml is readable")
}

/// Returns service name -> (env key -> entry), where an entry is `Some(value)` for an inline
/// value or `None` when the key is declared with `sync: false`.
fn env_by_service(text: &str) -> BTreeMap<String, BTreeMap<String, Option<String>>> {
    let mut services: BTreeMap<String, BTreeMap<String, Option<String>>> = BTreeMap::new();
    let mut current: Option<String> = None;
    let mut key: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if line.starts_with("  - type:") {
            current = None;
            key = None;
        }
        if let Some(n) = line.strip_prefix("    name: ") {
            current = Some(n.trim().to_string());
            services.entry(n.trim().to_string()).or_default();
        }
        if let Some(k) = trimmed.strip_prefix("- key: ") {
            key = Some(k.trim().to_string());
            if let (Some(svc), Some(k)) = (&current, &key) {
                services
                    .get_mut(svc)
                    .expect("service exists")
                    .insert(k.clone(), None);
            }
        }
        if let (Some(svc), Some(k)) = (&current, &key) {
            if let Some(v) = trimmed.strip_prefix("value: ") {
                services
                    .get_mut(svc)
                    .expect("service exists")
                    .insert(k.clone(), Some(v.trim().to_string()));
            }
        }
    }
    services
}

#[test]
fn secret_like_keys_are_never_inline() {
    let text = blueprint();
    for (svc, env) in env_by_service(&text) {
        for (key, value) in env {
            let secret_like = SECRET_LIKE.iter().any(|p| key.contains(p));
            if secret_like {
                assert!(
                    value.is_none(),
                    "{svc}: {key} must be declared with sync: false, not given an inline value"
                );
            }
        }
    }
}

#[test]
fn web_service_declares_every_production_required_key() {
    let text = blueprint();
    let services = env_by_service(&text);
    let web = services.get("nirapad-api").expect("nirapad-api service");
    for key in REQUIRED_IN_PRODUCTION {
        if *key == "MIGRATION_DATABASE_URL" {
            continue; // the release step reads it; the web process does not
        }
        assert!(web.contains_key(*key), "nirapad-api is missing {key}");
    }
}

#[test]
fn worker_declares_the_keys_it_needs() {
    let text = blueprint();
    let services = env_by_service(&text);
    let worker = services
        .get("nirapad-worker")
        .expect("nirapad-worker service");
    for key in [
        "DATABASE_URL",
        "SESSION_SIGNING_KEY",
        "AUDIT_CHECKPOINT_SECRET",
    ] {
        assert!(worker.contains_key(key), "nirapad-worker is missing {key}");
    }
}
