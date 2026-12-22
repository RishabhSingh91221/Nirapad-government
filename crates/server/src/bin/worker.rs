//! NIRAPAD background worker: runs the scheduler and the shared outbox against the database.
//! Job runners record results or fail visibly. No SMS, email, push, or webhook dispatch exists.
//!
//! Environment:
//!   DATABASE_URL       runtime role URL (required)
//!   NIRAPAD_ENV        development | staging | production
//!   WORKER_ID          lease owner name (default: host name and process id)
//!   WORKER_LEASE_SECS  lease length in seconds (default 60)
//!   WORKER_ONCE        if set to 1, process one cycle of due work and exit (tests and CI)
//!   STORAGE_DIR        local object store root (development and staging only). Production
//!                      uses R2 (S3_* settings) in production and refuses to start without them (H5).
//!   STORAGE_LINK_SECRET  signing secret for local links (optional; workers never create links)
//!   BACKUP_DIR         directory with backup files and a SHA256SUMS manifest (optional)
//!   DRIFT_ENVIRONMENT  environment whose approved configuration baseline the drift check uses
//!   AUDIT_ANCHOR_DIR   off-host directory for audit anchors (optional; needs AUDIT_CHECKPOINT_SECRET)

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use nirapad_server::config::Environment;
use nirapad_server::db;
use nirapad_server::jobs::{
    self,
    pg::PgJobStore,
    runners::{JobContext, JobHandler},
};
use nirapad_server::outbox::worker::{handle_once_with, WorkerError};
use nirapad_server::outbox::PgOutbox;
use nirapad_server::storage::{LocalStore, ObjectStore};

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn object_store(production: bool) -> Arc<dyn ObjectStore> {
    if production {
        match nirapad_server::storage::r2_from_env() {
            Some(store) => return store,
            None => {
                eprintln!("NIRAPAD: production object storage needs S3_ENDPOINT, S3_BUCKET, S3_ACCESS_KEY_ID and S3_SECRET_ACCESS_KEY");
                std::process::exit(1);
            }
        }
    }
    let root = std::env::var("STORAGE_DIR").unwrap_or_else(|_| "/tmp/nirapad-objects".into());
    let secret = std::env::var("STORAGE_LINK_SECRET").unwrap_or_default();
    Arc::new(LocalStore::new(PathBuf::from(root), secret.as_bytes()))
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("NIRAPAD: DATABASE_URL is not set");
        std::process::exit(1);
    };
    let pool = match db::pool(&url, 4) {
        Ok(p) => p,
        Err(_) => {
            eprintln!("NIRAPAD: DATABASE_URL is invalid");
            std::process::exit(1);
        }
    };
    let production = std::env::var("NIRAPAD_ENV")
        .ok()
        .and_then(|v| Environment::parse(&v))
        .map(|e| e.is_production())
        .unwrap_or(false);
    let owner = std::env::var("WORKER_ID").unwrap_or_else(|_| {
        format!(
            "{}-{}",
            std::env::var("HOSTNAME").unwrap_or_else(|_| "worker".into()),
            std::process::id()
        )
    });
    let lease: i64 = std::env::var("WORKER_LEASE_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(60);
    let once = std::env::var("WORKER_ONCE").as_deref() == Ok("1");

    let handler = JobHandler {
        ctx: JobContext {
            db: pool.clone(),
            objects: object_store(production),
            anchor_dir: std::env::var("AUDIT_ANCHOR_DIR")
                .ok()
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            drift_environment: std::env::var("DRIFT_ENVIRONMENT")
                .ok()
                .filter(|v| !v.is_empty()),
            backup_dir: std::env::var("BACKUP_DIR")
                .ok()
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
        },
    };

    tracing::info!(owner = %owner, "nirapad-worker starting (Phase 0 shadow)");
    let jobs_store = PgJobStore::new(pool.clone());
    let store = PgOutbox::new(pool);
    let mut jitter = 0.5f64;

    if once {
        // Record due job slots, then drain what is available, then exit.
        if let Err(e) = jobs::tick(&jobs_store, now_unix()).await {
            tracing::warn!(error = ?e, "job scheduling failed");
        }
        loop {
            match handle_once_with(&store, &owner, now_unix(), lease, &handler, jitter).await {
                Err(WorkerError::Store) => break,
                Ok(false) => break,
                Ok(true) | Err(_) => {}
            }
            jitter = (jitter * 37.0 + 0.11) % 1.0;
        }
        tracing::info!("worker cycle complete");
        return;
    }

    let shutdown = tokio::signal::ctrl_c();
    tokio::pin!(shutdown);
    loop {
        if let Err(e) = jobs::tick(&jobs_store, now_unix()).await {
            tracing::warn!(error = ?e, "job scheduling failed");
        }
        let idle = tokio::select! {
            _ = &mut shutdown => {
                tracing::info!("shutdown requested");
                break;
            }
            r = handle_once_with(&store, &owner, now_unix(), lease, &handler, jitter) => {
                matches!(r, Ok(false))
            }
        };
        jitter = (jitter * 37.0 + 0.11) % 1.0;
        if idle {
            tokio::select! {
                _ = &mut shutdown => break,
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            }
        }
    }
}
