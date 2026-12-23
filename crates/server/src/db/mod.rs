//! PostgreSQL access. The server connects as the least-privilege runtime role.
//! Migrations are applied separately by the `nirapad-migrate` binary, as the owner role,
//! as the release step (spec §3).

use std::str::FromStr;

use deadpool_postgres::{Manager, ManagerConfig, Pool, RecyclingMethod};
use thiserror::Error;
use tokio_postgres::NoTls;

pub type Db = Pool;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("database url is invalid")]
    BadUrl,
    #[error("database unavailable")]
    Unavailable,
    #[error("database query failed")]
    Query,
    #[error("migration {0} failed")]
    Migration(String),
}

/// Forward-only migrations in order. Applied files are never edited (spec §4).
pub const MIGRATIONS: &[(&str, &str)] = &[
    (
        "0001_core",
        include_str!("../../../../db/migrations/0001_core.sql"),
    ),
    (
        "0002_workflows",
        include_str!("../../../../db/migrations/0002_workflows.sql"),
    ),
    (
        "0003_roles_least_privilege",
        include_str!("../../../../db/migrations/0003_roles_least_privilege.sql"),
    ),
    (
        "0004_passkeys_totp",
        include_str!("../../../../db/migrations/0004_passkeys_totp.sql"),
    ),
    (
        "0005_login_attempts",
        include_str!("../../../../db/migrations/0005_login_attempts.sql"),
    ),
    (
        "0007_citizen",
        include_str!("../../../../db/migrations/0007_citizen.sql"),
    ),
    (
        "0012_maps",
        include_str!("../../../../db/migrations/0012_maps.sql"),
    ),
    (
        "0013_sessions_mfa",
        include_str!("../../../../db/migrations/0013_sessions_mfa.sql"),
    ),
    (
        "0014_passkey_ceremonies",
        include_str!("../../../../db/migrations/0014_passkey_ceremonies.sql"),
    ),
    (
        "0015_platform_modules",
        include_str!("../../../../db/migrations/0015_platform_modules.sql"),
    ),
    (
        "0016_incidents_drift",
        include_str!("../../../../db/migrations/0016_incidents_drift.sql"),
    ),
    (
        "0017_dataset_versions",
        include_str!("../../../../db/migrations/0017_dataset_versions.sql"),
    ),
    (
        "0018_staged_dataset",
        include_str!("../../../../db/migrations/0018_staged_dataset.sql"),
    ),
    (
        "0019_erasure_requester",
        include_str!("../../../../db/migrations/0019_erasure_requester.sql"),
    ),
    (
        "0020_quality_and_system_account",
        include_str!("../../../../db/migrations/0020_quality_and_system_account.sql"),
    ),
    (
        "0021_break_glass",
        include_str!("../../../../db/migrations/0021_break_glass.sql"),
    ),
    (
        "0022_passkey_recovery",
        include_str!("../../../../db/migrations/0022_passkey_recovery.sql"),
    ),
    (
        "0023_alert_approval_guard",
        include_str!("../../../../db/migrations/0023_alert_approval_guard.sql"),
    ),
    (
        "0024_change_requests",
        include_str!("../../../../db/migrations/0024_change_requests.sql"),
    ),
    (
        "0025_kill_switch",
        include_str!("../../../../db/migrations/0025_kill_switch.sql"),
    ),
    (
        "0026_acquisition_sources",
        include_str!("../../../../db/migrations/0026_acquisition_sources.sql"),
    ),
    (
        "0027_metadata_dependencies",
        include_str!("../../../../db/migrations/0027_metadata_dependencies.sql"),
    ),
    (
        "0028_append_only_grants",
        include_str!("../../../../db/migrations/0028_append_only_grants.sql"),
    ),
    (
        "0029_report_publications",
        include_str!("../../../../db/migrations/0029_report_publications.sql"),
    ),
    (
        "0030_publication_status_events",
        include_str!("../../../../db/migrations/0030_publication_status_events.sql"),
    ),
    (
        "0031_dataset_known_as_of",
        include_str!("../../../../db/migrations/0031_dataset_known_as_of.sql"),
    ),
    (
        "0032_login_attempt_digests",
        include_str!("../../../../db/migrations/0032_login_attempt_digests.sql"),
    ),
    (
        "0033_access_reviews",
        include_str!("../../../../db/migrations/0033_access_reviews.sql"),
    ),
    (
        "0034_field_tasks",
        include_str!("../../../../db/migrations/0034_field_tasks.sql"),
    ),
    (
        "0035_field_evidence_conflicts",
        include_str!("../../../../db/migrations/0035_field_evidence_conflicts.sql"),
    ),
    (
        "0036_public_citizen",
        include_str!("../../../../db/migrations/0036_public_citizen.sql"),
    ),
    (
        "0037_scientific_runs",
        include_str!("../../../../db/migrations/0037_scientific_runs.sql"),
    ),
    (
        "0038_service_identities",
        include_str!("../../../../db/migrations/0038_service_identities.sql"),
    ),
    (
        "0039_retention_legal_holds",
        include_str!("../../../../db/migrations/0039_retention_legal_holds.sql"),
    ),
    (
        "0040_dataset_lifecycle",
        include_str!("../../../../db/migrations/0040_dataset_lifecycle.sql"),
    ),
    (
        "0041_source_license_reviews",
        include_str!("../../../../db/migrations/0041_source_license_reviews.sql"),
    ),
    (
        "0042_upload_review_decisions",
        include_str!("../../../../db/migrations/0042_upload_review_decisions.sql"),
    ),
    (
        "0043_upload_intake_metadata",
        include_str!("../../../../db/migrations/0043_upload_intake_metadata.sql"),
    ),
    (
        "0044_geo_validity_periods",
        include_str!("../../../../db/migrations/0044_geo_validity_periods.sql"),
    ),
    (
        "0045_staged_uploads",
        include_str!("../../../../db/migrations/0045_staged_uploads.sql"),
    ),
];

/// Builds the runtime pool. TLS is not yet supported by this build; a remote TLS-only
/// database (for example Neon) needs the TLS connector before it can be used.
pub fn pool(url: &str, max_size: usize) -> Result<Db, DbError> {
    let pg = tokio_postgres::Config::from_str(url).map_err(|_| DbError::BadUrl)?;
    let mgr = Manager::from_config(
        pg,
        NoTls,
        ManagerConfig {
            recycling_method: RecyclingMethod::Fast,
        },
    );
    Pool::builder(mgr)
        .max_size(max_size)
        .build()
        .map_err(|_| DbError::BadUrl)
}

/// Applies unapplied migrations, each in its own transaction. Returns the names applied.
pub async fn migrate(url: &str) -> Result<Vec<String>, DbError> {
    let (mut client, conn) = tokio_postgres::connect(url, NoTls)
        .await
        .map_err(|_| DbError::Unavailable)?;
    tokio::spawn(async move {
        let _ = conn.await;
    });
    // Serialises concurrent runs (for example two releases, or parallel test binaries).
    client
        .execute("SELECT pg_advisory_lock(727274)", &[])
        .await
        .map_err(|_| DbError::Query)?;
    let result = run_migrations(&mut client).await;
    let _ = client
        .execute("SELECT pg_advisory_unlock(727274)", &[])
        .await;
    result
}

async fn run_migrations(client: &mut tokio_postgres::Client) -> Result<Vec<String>, DbError> {
    client
        .batch_execute(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version    TEXT PRIMARY KEY,
                applied_at TIMESTAMPTZ NOT NULL DEFAULT now()
            )",
        )
        .await
        .map_err(|_| DbError::Query)?;

    let mut applied = Vec::new();
    for (name, sql) in MIGRATIONS {
        let done = client
            .query_opt(
                "SELECT 1 FROM schema_migrations WHERE version = $1",
                &[name],
            )
            .await
            .map_err(|_| DbError::Query)?;
        if done.is_some() {
            continue;
        }
        let tx = client.transaction().await.map_err(|_| DbError::Query)?;
        tx.batch_execute(sql)
            .await
            .map_err(|_| DbError::Migration(name.to_string()))?;
        tx.execute(
            "INSERT INTO schema_migrations (version) VALUES ($1)",
            &[name],
        )
        .await
        .map_err(|_| DbError::Query)?;
        tx.commit().await.map_err(|_| DbError::Query)?;
        applied.push(name.to_string());
    }
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_in_order_and_non_empty() {
        let names: Vec<&str> = MIGRATIONS.iter().map(|(n, _)| *n).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        assert!(MIGRATIONS.iter().all(|(_, sql)| !sql.trim().is_empty()));
    }

    #[test]
    fn every_migration_file_is_registered() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../db/migrations");
        for entry in std::fs::read_dir(dir).expect("migrations directory") {
            let path = entry.expect("directory entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("sql") {
                continue;
            }
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .expect("utf-8 migration name")
                .to_string();
            assert!(
                MIGRATIONS.iter().any(|(n, _)| *n == stem),
                "migration {stem} exists on disk but is not registered in MIGRATIONS"
            );
        }
    }

    #[test]
    fn bad_url_is_refused_without_leaking_it() {
        let e = pool("not a url at all \u{0}", 1).expect_err("refused");
        assert!(!format!("{e}").contains("not a url"));
    }
}
