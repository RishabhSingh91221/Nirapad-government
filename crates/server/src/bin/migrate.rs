//! Release step: applies database migrations as the owner role.
//! Reads MIGRATION_DATABASE_URL only. The server itself never runs migrations.

use nirapad_server::db;

#[tokio::main]
async fn main() {
    let Ok(url) = std::env::var("MIGRATION_DATABASE_URL") else {
        eprintln!("NIRAPAD: MIGRATION_DATABASE_URL is not set");
        std::process::exit(1);
    };
    match db::migrate(&url).await {
        Ok(applied) if applied.is_empty() => println!("migrations: up to date"),
        Ok(applied) => println!("migrations applied: {}", applied.join(", ")),
        Err(e) => {
            eprintln!("NIRAPAD: migration failed: {e}");
            std::process::exit(1);
        }
    }
}
