//! Job runners. A runner does one piece of recorded work for a claimed slot. It returns an error
//! when the work fails, so the outbox retries it and dead-letters it after the attempt limit,
//! which makes the failure visible. No runner dispatches an alert.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;

use crate::audit::pg::PgAuditStore;
use crate::audit::store::AuditStore;
use crate::db::Db;
use crate::drift::{DriftService, PgDriftStore};
use crate::hazard::service::HazardStore;
use crate::hazard::{HazardService, PgHazardStore};
use crate::incidents::{IncidentService, PgIncidentStore};
use crate::ingest::quality::parse_day;
use crate::ops;
use crate::outbox::worker::{default_handler, EventHandler};
use crate::privacy::{self, SYSTEM_ACCOUNT_EMAIL};
use crate::storage::ObjectStore;

/// Login attempts are kept this many days, then deleted (review defect L9).
pub const LOGIN_ATTEMPT_RETENTION_DAYS: i32 = 90;
/// Sessions are kept this many days after they end, then deleted.
pub const SESSION_RETENTION_DAYS: i32 = 7;
/// Erasure requests processed in one retention run.
const ERASURE_BATCH: i64 = 20;
/// Dataset whose latest version feeds hazard evaluation.
const READINGS_DATASET: &str = "water_level_readings";
/// A reading older than this many days is not used for evaluation. Nothing is substituted.
pub const MAX_READING_AGE_DAYS: i64 = 2;
/// Configuration keys fingerprinted by the drift check. Values are never stored, and no secret
/// may appear in this list (a test enforces that).
pub const DRIFT_KEYS: &[&str] = &[
    "NIRAPAD_ENV",
    "WORKER_LEASE_SECS",
    "BACKUP_DIR",
    "STORAGE_DIR",
];

#[derive(Clone)]
pub struct JobContext {
    pub db: Db,
    pub objects: Arc<dyn ObjectStore>,
    /// Directory holding backup files and a `SHA256SUMS` manifest.
    pub backup_dir: Option<PathBuf>,
    /// Environment whose approved configuration baseline the drift check compares against.
    pub drift_environment: Option<String>,
    /// Off-host directory for audit anchors. `None` disables anchoring.
    pub anchor_dir: Option<PathBuf>,
}

/// Outbox handler: a job tick runs its runner; any other topic uses the Phase 0 handler.
pub struct JobHandler {
    pub ctx: JobContext,
}

#[async_trait]
impl EventHandler for JobHandler {
    async fn handle(&self, topic: &str, payload: &str) -> Result<(), String> {
        if topic != super::TOPIC {
            return default_handler(topic, payload);
        }
        let spec = super::validate_tick(payload)?;
        run(spec.name, &self.ctx).await
    }
}

/// Runs one job by name. A name without a runner is refused.
pub async fn run(name: &str, ctx: &JobContext) -> Result<(), String> {
    match name {
        "evaluation" => evaluation(ctx).await,
        "token_cleanup" => token_cleanup(ctx).await,
        "retention" => retention(ctx).await,
        "backup_check" => backup_check(ctx).await,
        "verifier" => verifier(ctx).await,
        "drift_check" => drift_check(ctx).await,
        "access_review_overdue" => access_review_overdue(ctx).await,
        other => Err(format!("no runner for job {other}")),
    }
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn query_failed(_: tokio_postgres::Error) -> String {
    "query failed".to_string()
}

async fn conn(db: &Db) -> Result<deadpool_postgres::Object, String> {
    db.get()
        .await
        .map_err(|_| "database unavailable".to_string())
}

struct Reading {
    unit_code: String,
    day: i64,
    level_m: f64,
}

/// Evaluates each unit's newest recent reading from the latest published readings version.
/// Readings that are too old, unknown to the geography, or unchanged since the last evaluation
/// are not evaluated, so every transition recorded has new evidence behind it.
async fn evaluation(ctx: &JobContext) -> Result<(), String> {
    let hazard = PgHazardStore::new(ctx.db.clone());
    if hazard
        .latest_approved()
        .await
        .map_err(|e| e.to_string())?
        .is_none()
    {
        return Err("no approved hazard thresholds".to_string());
    }
    let (readings, skipped_rows) = latest_readings(&ctx.db).await?;
    let now = now_unix();
    let today = now.div_euclid(86_400);
    let (mut evaluated, mut stale, mut unknown_unit, mut unchanged) =
        (0usize, 0usize, 0usize, 0usize);
    for r in &readings {
        if today - r.day > MAX_READING_AGE_DAYS {
            stale += 1;
            continue;
        }
        let Some(unit_id) = unit_id_for(&ctx.db, &r.unit_code).await? else {
            unknown_unit += 1;
            continue;
        };
        let current = hazard
            .get_unit_state(unit_id)
            .await
            .map_err(|e| e.to_string())?;
        if current.is_some_and(|s| s.last_level == r.level_m) {
            unchanged += 1;
            continue;
        }
        HazardService::evaluate(&hazard, unit_id, r.level_m, now)
            .await
            .map_err(|e| format!("hazard evaluation failed: {e}"))?;
        evaluated += 1;
    }
    tracing::info!(
        evaluated,
        stale,
        unknown_unit,
        unchanged,
        skipped_rows,
        "hazard evaluation run"
    );
    Ok(())
}

/// The newest reading per unit in the latest readings version, and how many rows were unusable.
async fn latest_readings(db: &Db) -> Result<(Vec<Reading>, usize), String> {
    let c = conn(db).await?;
    let rows = c
        .query(
            "SELECT r.payload->>'unit_code', r.payload->>'observed_on', r.payload->>'level_m'
               FROM datasets d
               JOIN dataset_versions v ON v.dataset_id = d.id
               JOIN dataset_version_rows r ON r.version_id = v.id
              WHERE d.code = $1
                AND v.version_no = (SELECT MAX(v2.version_no)
                                      FROM dataset_versions v2
                                     WHERE v2.dataset_id = d.id)",
            &[&READINGS_DATASET],
        )
        .await
        .map_err(query_failed)?;
    let mut newest: HashMap<String, Reading> = HashMap::new();
    let mut skipped = 0usize;
    for row in &rows {
        let unit: Option<String> = row.get(0);
        let day_text: Option<String> = row.get(1);
        let level_text: Option<String> = row.get(2);
        let day = day_text.as_deref().and_then(parse_day);
        let level = level_text
            .as_deref()
            .and_then(|t| t.trim().parse::<f64>().ok());
        let (Some(unit_code), Some(day), Some(level_m)) = (unit, day, level) else {
            skipped += 1;
            continue;
        };
        let keep_existing = newest.get(&unit_code).is_some_and(|r| r.day >= day);
        if !keep_existing {
            newest.insert(
                unit_code.clone(),
                Reading {
                    unit_code,
                    day,
                    level_m,
                },
            );
        }
    }
    Ok((newest.into_values().collect(), skipped))
}

async fn unit_id_for(db: &Db, code: &str) -> Result<Option<i64>, String> {
    let c = conn(db).await?;
    let row = c
        .query_opt(
            "SELECT id FROM geo_units WHERE code = $1 AND valid_to IS NULL",
            &[&code],
        )
        .await
        .map_err(query_failed)?;
    Ok(row.map(|r| r.get::<_, i64>(0)))
}

/// Deletes sessions that ended more than `SESSION_RETENTION_DAYS` ago.
/// Counts undecided access reviews past their due time and records the count in the log.
/// It never revokes access: a review that is overdue must be escalated by a person.
async fn access_review_overdue(ctx: &JobContext) -> Result<(), String> {
    let c = conn(&ctx.db).await?;
    let row = c
        .query_one(
            "SELECT count(*) FROM access_review_items WHERE decision IS NULL AND due_at < $1",
            &[&now_unix()],
        )
        .await
        .map_err(query_failed)?;
    let overdue: i64 = row.get(0);
    if overdue > 0 {
        tracing::warn!(
            overdue,
            "access reviews are past their due time and need escalation"
        );
    }
    Ok(())
}

async fn token_cleanup(ctx: &JobContext) -> Result<(), String> {
    let c = conn(&ctx.db).await?;
    c.execute(
        "DELETE FROM sessions
          WHERE expires_at < now() - make_interval(days => $1::int)
             OR (revoked_at IS NOT NULL AND revoked_at < now() - make_interval(days => $1::int))",
        &[&SESSION_RETENTION_DAYS],
    )
    .await
    .map_err(query_failed)?;
    Ok(())
}

/// Deletes old login attempts, then processes pending erasure requests.
async fn retention(ctx: &JobContext) -> Result<(), String> {
    {
        let c = conn(&ctx.db).await?;
        c.execute(
            "DELETE FROM login_attempts WHERE attempted_at < now() - make_interval(days => $1::int)",
            &[&LOGIN_ATTEMPT_RETENTION_DAYS],
        )
        .await
        .map_err(query_failed)?;
    }
    privacy::process_erasures(&ctx.db, &*ctx.objects, ERASURE_BATCH)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Verifies every backup file named in `SHA256SUMS` against its recorded checksum and records
/// each result. A failed file, a missing or empty manifest, or no backup directory fails the job.
async fn backup_check(ctx: &JobContext) -> Result<(), String> {
    let dir = ctx
        .backup_dir
        .as_deref()
        .ok_or_else(|| "backup directory is not configured".to_string())?;
    let manifest = std::fs::read_to_string(dir.join("SHA256SUMS"))
        .map_err(|_| "backup manifest is missing".to_string())?;
    let c = conn(&ctx.db).await?;
    let mut checked = 0usize;
    let mut failed = 0usize;
    for line in manifest.lines().filter(|l| !l.trim().is_empty()) {
        let (expected, name) = line
            .split_once("  ")
            .ok_or_else(|| "malformed backup manifest line".to_string())?;
        if !safe_file_name(name) {
            return Err("unsafe file name in backup manifest".to_string());
        }
        let check = ops::verify_backup(&dir.join(name), expected)
            .map_err(|_| "backup file unreadable".to_string())?;
        c.execute(
            "INSERT INTO backup_checks (file_name, expected_sha256, actual_sha256, ok)
             VALUES ($1, $2, $3, $4)",
            &[
                &name,
                &check.expected_sha256,
                &check.actual_sha256,
                &check.ok,
            ],
        )
        .await
        .map_err(query_failed)?;
        checked += 1;
        if !check.ok {
            failed += 1;
        }
    }
    if checked == 0 {
        return Err("backup manifest lists no files".to_string());
    }
    if failed > 0 {
        return Err(format!("{failed} backup file(s) failed verification"));
    }
    Ok(())
}

/// Re-verifies the whole audit chain. A broken chain fails the job, so it is dead-lettered and
/// shows up in the operations views.
async fn verifier(ctx: &JobContext) -> Result<(), String> {
    let store = PgAuditStore::new(ctx.db.clone());
    store
        .verify()
        .await
        .map_err(|e| format!("audit chain check failed: {e}"))?;
    let Some(dir) = ctx.anchor_dir.as_deref() else {
        return Ok(());
    };
    // Off-host anchoring: every earlier anchor must still match the chain, and the current head
    // is anchored. A rewrite or a truncation of the database chain fails this job.
    let secret = std::env::var("AUDIT_CHECKPOINT_SECRET")
        .map_err(|_| "AUDIT_CHECKPOINT_SECRET is not set".to_string())?;
    let records = store
        .all_records()
        .await
        .map_err(|e| format!("audit records unavailable: {e}"))?;
    let path = dir.join(crate::audit::anchors::ANCHOR_FILE);
    let existing = crate::audit::anchors::read(&path)?;
    nirapad_audit_core::anchor::verify_anchors(&records, &existing, secret.as_bytes())
        .map_err(|e| format!("off-host anchors disagree with the chain: {e}"))?;
    if let Some(head) = records.last() {
        if existing.last().map(|a| a.last_id) != Some(head.event.seq) {
            let cp = nirapad_audit_core::checkpoint::sign_checkpoint(
                head.event.seq,
                &head.hash,
                secret.as_bytes(),
            );
            crate::audit::anchors::append(&path, &cp)?;
        }
    }
    Ok(())
}

/// Compares the worker's fingerprinted configuration with the approved baseline. A difference
/// opens a high-severity incident inside the drift service; the job itself completes, because the
/// incident is the record and a failing job would hide the finding behind retries.
async fn drift_check(ctx: &JobContext) -> Result<(), String> {
    let environment = ctx
        .drift_environment
        .as_deref()
        .ok_or_else(|| "drift environment is not configured".to_string())?;
    let running: BTreeMap<String, String> = DRIFT_KEYS
        .iter()
        .map(|k| ((*k).to_string(), std::env::var(k).unwrap_or_default()))
        .collect();
    let system = system_account_id(&ctx.db).await?;
    let report = drift_service(&ctx.db)
        .check(environment, running, system, now_unix())
        .await
        .map_err(|e| format!("drift check failed: {e:?}"))?;
    if !report.ok {
        tracing::warn!(
            findings = report.findings.len(),
            "configuration drift recorded"
        );
    }
    Ok(())
}

fn drift_service(db: &Db) -> DriftService {
    DriftService::new(
        Arc::new(PgDriftStore::new(db.clone())),
        IncidentService::new(Arc::new(PgIncidentStore::new(db.clone()))),
    )
}

async fn system_account_id(db: &Db) -> Result<i64, String> {
    let c = conn(db).await?;
    let row = c
        .query_opt(
            "SELECT id FROM users WHERE email = $1",
            &[&SYSTEM_ACCOUNT_EMAIL],
        )
        .await
        .map_err(query_failed)?;
    row.map(|r| r.get::<_, i64>(0))
        .ok_or_else(|| "system account is missing; run the migrations".to_string())
}

fn safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_cannot_escape_the_backup_directory() {
        assert!(safe_file_name("nirapad-2026-12-22.dump"));
        assert!(!safe_file_name("../etc/passwd"));
        assert!(!safe_file_name("a/b"));
        assert!(!safe_file_name(".."));
        assert!(!safe_file_name(""));
    }

    #[test]
    fn retention_windows_are_fixed_and_positive() {
        assert_eq!(LOGIN_ATTEMPT_RETENTION_DAYS, 90);
        const _: () = assert!(SESSION_RETENTION_DAYS > 0);
        const _: () = assert!(MAX_READING_AGE_DAYS >= 1);
    }

    #[test]
    fn drift_keys_hold_no_secret_names() {
        for key in DRIFT_KEYS {
            let k = key.to_ascii_uppercase();
            for banned in ["SECRET", "PASSWORD", "TOKEN", "KEY_", "_KEY", "PRIVATE"] {
                assert!(!k.contains(banned), "drift key {k} looks like a secret");
            }
        }
    }

    #[test]
    fn every_scheduled_job_has_a_runner_name() {
        for job in super::super::JOBS {
            assert!(
                matches!(
                    job.name,
                    "evaluation"
                        | "token_cleanup"
                        | "retention"
                        | "backup_check"
                        | "verifier"
                        | "drift_check"
                        | "access_review_overdue"
                ),
                "scheduled job {} has no runner",
                job.name
            );
        }
    }
}
