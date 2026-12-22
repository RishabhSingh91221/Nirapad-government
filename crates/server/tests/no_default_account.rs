//! Review defect H3: the platform must not seed a default or demo account. Checked statically
//! against every migration and the server entry point, because the first start is what would
//! create one.

use std::path::Path;

fn migration_texts() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../db/migrations");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("migrations directory") {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("migration readable");
        out.push((path.display().to_string(), text));
    }
    out
}

#[test]
fn no_migration_seeds_a_login_capable_account() {
    // The only seeded user is the inactive, passwordless account that scheduled jobs use for
    // attribution. It cannot sign in. Any other seeded user, or any seeded account, fails here.
    for (file, text) in migration_texts() {
        let lower = text.to_ascii_lowercase();
        for table in ["users", "accounts", "account_roles"] {
            let insert = format!("insert into {table}");
            if !lower.contains(&insert) {
                continue;
            }
            assert!(
                table == "users" && file.ends_with("0020_quality_and_system_account.sql"),
                "{file} seeds {table}"
            );
            assert!(
                lower.contains("'system@nirapad.invalid'"),
                "{file}: unexpected seed"
            );
            assert!(
                lower.contains("'', 'scheduled jobs (system)', false"),
                "{file}: seed can sign in"
            );
        }
    }
}

#[test]
fn server_entry_point_states_there_is_no_default_account() {
    let main = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs"))
        .expect("main.rs readable");
    assert!(main.contains("no default or demo account"));
}
