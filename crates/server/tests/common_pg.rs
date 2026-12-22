//! Shared helpers for PostgreSQL tests. Included with `mod common_pg;` from each test file.
#![allow(dead_code)]

use nirapad_server::db;

pub fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("{k} must be set for database tests"))
}

pub fn unique() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

/// Applies migrations as the owner and returns (owner pool, runtime pool).
pub async fn pools(app_size: usize) -> (db::Db, db::Db) {
    db::migrate(&env("TEST_MIGRATION_URL"))
        .await
        .expect("migrations");
    let owner = db::pool(&env("TEST_MIGRATION_URL"), 2).unwrap();
    let app = db::pool(&env("TEST_DATABASE_URL"), app_size).unwrap();
    (owner, app)
}

/// Inserts `n` users with unique emails and returns their ids.
pub async fn users(owner: &db::Db, n: usize) -> Vec<i64> {
    let tag = unique();
    let c = owner.get().await.unwrap();
    let mut ids = Vec::new();
    for i in 0..n {
        let row = c
            .query_one(
                "INSERT INTO users (email, password_hash) VALUES ($1, 'x') RETURNING id",
                &[&format!("store-{tag}-{i}@test.invalid")],
            )
            .await
            .unwrap();
        ids.push(row.get::<_, i64>(0));
    }
    ids
}

/// Inserts one district-level geo unit with a unique code.
pub async fn unit(owner: &db::Db) -> i64 {
    let tag = unique();
    let c = owner.get().await.unwrap();
    c.query_one(
        "INSERT INTO geo_units (code, name_en, level) VALUES ($1, 'Test unit', 'district') RETURNING id",
        &[&format!("UNIT-{tag}")],
    )
    .await
    .unwrap()
    .get::<_, i64>(0)
}
