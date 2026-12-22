//! PostgreSQL audit log (table `audit_events`, migration 0001).
//! Appends run under a transaction-scoped advisory lock, so two writers can never fork the chain.

use async_trait::async_trait;
use nirapad_audit_core::{row_hash, verify_chain, AuditEvent, AuditRecord, GENESIS_HASH};

use super::store::{AuditStore, AuditStoreError};
use crate::db::Db;

/// Advisory lock key for the audit chain. Distinct from the migration lock.
pub const CHAIN_LOCK: i64 = 727_275;

pub struct PgAuditStore {
    db: Db,
}

impl PgAuditStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

fn db_err<E: std::fmt::Debug>(_: E) -> AuditStoreError {
    AuditStoreError::Unavailable
}

#[async_trait]
impl AuditStore for PgAuditStore {
    async fn append(
        &self,
        actor: &str,
        action: &str,
        detail: &str,
        correlation_id: &str,
        occurred_at_unix: i64,
    ) -> Result<AuditRecord, AuditStoreError> {
        let mut c = self.db.get().await.map_err(db_err)?;
        let tx = c.transaction().await.map_err(db_err)?;
        tx.execute("SELECT pg_advisory_xact_lock($1)", &[&CHAIN_LOCK])
            .await
            .map_err(db_err)?;
        let last = tx
            .query_opt(
                "SELECT seq, row_hash FROM audit_events ORDER BY seq DESC LIMIT 1",
                &[],
            )
            .await
            .map_err(db_err)?;
        let (seq, prev_hash) = match last {
            Some(r) => ((r.get::<_, i64>(0) as u64) + 1, r.get::<_, String>(1)),
            None => (1, GENESIS_HASH.to_string()),
        };
        let event = AuditEvent {
            seq,
            prev_hash,
            actor: actor.into(),
            action: action.into(),
            detail: detail.into(),
            correlation_id: correlation_id.into(),
            occurred_at_unix,
        };
        let hash = row_hash(&event);
        tx.execute(
            "INSERT INTO audit_events
                (seq, prev_hash, actor, action, detail, correlation_id, occurred_at, row_hash)
             VALUES ($1, $2, $3, $4, $5, $6, to_timestamp($7::bigint), $8)",
            &[
                &(seq as i64),
                &event.prev_hash,
                &event.actor,
                &event.action,
                &event.detail,
                &event.correlation_id,
                &occurred_at_unix,
                &hash,
            ],
        )
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(AuditRecord { event, hash })
    }

    async fn verify(&self) -> Result<(), AuditStoreError> {
        let c = self.db.get().await.map_err(db_err)?;
        let rows = c
            .query(
                "SELECT seq, prev_hash, actor, action, detail, correlation_id,
                        extract(epoch FROM occurred_at)::bigint, row_hash
                   FROM audit_events ORDER BY seq",
                &[],
            )
            .await
            .map_err(db_err)?;
        let records: Vec<AuditRecord> = rows
            .iter()
            .map(|r| AuditRecord {
                event: AuditEvent {
                    seq: r.get::<_, i64>(0) as u64,
                    prev_hash: r.get(1),
                    actor: r.get(2),
                    action: r.get(3),
                    detail: r.get(4),
                    correlation_id: r.get(5),
                    occurred_at_unix: r.get(6),
                },
                hash: r.get(7),
            })
            .collect();
        verify_chain(&records).map_err(|e| AuditStoreError::Chain(e.to_string()))
    }

    async fn len(&self) -> Result<usize, AuditStoreError> {
        let c = self.db.get().await.map_err(db_err)?;
        let n: i64 = c
            .query_one("SELECT count(*) FROM audit_events", &[])
            .await
            .map_err(db_err)?
            .get(0);
        Ok(n as usize)
    }
}

impl PgAuditStore {
    /// Every record in sequence order, for export and for checking off-host anchors.
    pub async fn all_records(&self) -> Result<Vec<AuditRecord>, AuditStoreError> {
        let c = self.db.get().await.map_err(db_err)?;
        let rows = c
            .query(
                "SELECT seq, prev_hash, actor, action, detail, correlation_id,
                        extract(epoch FROM occurred_at)::bigint, row_hash
                   FROM audit_events ORDER BY seq",
                &[],
            )
            .await
            .map_err(db_err)?;
        Ok(rows
            .iter()
            .map(|r| AuditRecord {
                event: AuditEvent {
                    seq: r.get::<_, i64>(0) as u64,
                    prev_hash: r.get(1),
                    actor: r.get(2),
                    action: r.get(3),
                    detail: r.get(4),
                    correlation_id: r.get(5),
                    occurred_at_unix: r.get(6),
                },
                hash: r.get(7),
            })
            .collect())
    }

    pub async fn search(
        &self,
        actor: Option<&str>,
        action: Option<&str>,
        correlation_id: Option<&str>,
        from_unix: Option<i64>,
        to_unix: Option<i64>,
        limit: i64,
    ) -> Result<Vec<AuditRecord>, AuditStoreError> {
        let c = self.db.get().await.map_err(db_err)?;
        let limit = limit.clamp(1, 1000);
        let rows = c
            .query(
                "SELECT seq, prev_hash, actor, action, detail, correlation_id,
                        extract(epoch FROM occurred_at)::bigint, row_hash
                   FROM audit_events
                  WHERE ($1::text IS NULL OR actor = $1)
                    AND ($2::text IS NULL OR action = $2)
                    AND ($3::text IS NULL OR correlation_id = $3)
                    AND ($4::bigint IS NULL OR extract(epoch FROM occurred_at)::bigint >= $4)
                    AND ($5::bigint IS NULL OR extract(epoch FROM occurred_at)::bigint <= $5)
                  ORDER BY seq DESC
                  LIMIT $6",
                &[
                    &actor,
                    &action,
                    &correlation_id,
                    &from_unix,
                    &to_unix,
                    &limit,
                ],
            )
            .await
            .map_err(db_err)?;
        Ok(rows
            .iter()
            .map(|r| AuditRecord {
                event: AuditEvent {
                    seq: r.get::<_, i64>(0) as u64,
                    prev_hash: r.get(1),
                    actor: r.get(2),
                    action: r.get(3),
                    detail: r.get(4),
                    correlation_id: r.get(5),
                    occurred_at_unix: r.get(6),
                },
                hash: r.get(7),
            })
            .collect())
    }
}
