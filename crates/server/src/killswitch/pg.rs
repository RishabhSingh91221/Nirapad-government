//! PostgreSQL store for kill switch stops. Engagement and lifting take an advisory lock so two
//! writers cannot both pass the rules on the same stored state.

use nirapad_domain::killswitch::{KillSwitch, KillSwitchError, Stop, StopScope, Target};
use thiserror::Error;
use tokio_postgres::Row;

use crate::db::Db;

const LOCK_KEY: i64 = 7_101;

#[derive(Debug, Error, PartialEq)]
pub enum KillStoreError {
    #[error("kill switch rule: {0}")]
    Rule(KillSwitchError),
    #[error("store unavailable")]
    Unavailable,
}

fn unavailable<E>(_: E) -> KillStoreError {
    KillStoreError::Unavailable
}

fn scope_to_row(s: &StopScope) -> (&'static str, Option<String>, Option<i64>) {
    match s {
        StopScope::Global => ("global", None, None),
        StopScope::Component(c) => ("component", Some(c.clone()), None),
        StopScope::Dataset(d) => ("dataset", None, Some(*d)),
        StopScope::Unit(u) => ("unit", None, Some(*u)),
        StopScope::Device(d) => ("device", None, Some(*d)),
    }
}

fn stop_from_row(r: &Row) -> Result<Stop, KillStoreError> {
    let kind: String = r.get(1);
    let component: Option<String> = r.get(2);
    let id: Option<i64> = r.get(3);
    let scope = match (kind.as_str(), component, id) {
        ("global", None, None) => StopScope::Global,
        ("component", Some(c), None) => StopScope::Component(c),
        ("dataset", None, Some(d)) => StopScope::Dataset(d),
        ("unit", None, Some(u)) => StopScope::Unit(u),
        ("device", None, Some(d)) => StopScope::Device(d),
        _ => return Err(KillStoreError::Unavailable),
    };
    Ok(Stop {
        id: r.get(0),
        scope,
        reason: r.get(4),
        engaged_by: r.get(5),
        engaged_at: r.get(6),
        lifted_by: r.get(7),
        lifted_at: r.get(8),
    })
}

pub struct PgKillSwitchStore {
    db: Db,
}

impl PgKillSwitchStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, KillStoreError> {
        self.db.get().await.map_err(unavailable)
    }

    /// Every stop, in engagement order. Nothing is removed.
    pub async fn stops(&self) -> Result<Vec<Stop>, KillStoreError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT id, scope_kind, scope_component, scope_id, reason, engaged_by, engaged_at,
                        lifted_by, lifted_at
                   FROM kill_stops ORDER BY id",
                &[],
            )
            .await
            .map_err(unavailable)?;
        rows.iter().map(stop_from_row).collect()
    }

    pub async fn engage(
        &self,
        scope: StopScope,
        actor: i64,
        reason: &str,
        now: i64,
    ) -> Result<i64, KillStoreError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        tx.execute("SELECT pg_advisory_xact_lock($1)", &[&LOCK_KEY])
            .await
            .map_err(unavailable)?;
        let rows = tx
            .query(
                "SELECT id, scope_kind, scope_component, scope_id, reason, engaged_by, engaged_at,
                        lifted_by, lifted_at FROM kill_stops ORDER BY id",
                &[],
            )
            .await
            .map_err(unavailable)?;
        let mut ks =
            KillSwitch::from_stops(rows.iter().map(stop_from_row).collect::<Result<_, _>>()?);
        let id = ks
            .engage(scope, actor, reason, now)
            .map_err(KillStoreError::Rule)?;
        let stop = ks
            .stops()
            .iter()
            .find(|s| s.id == id)
            .cloned()
            .ok_or(KillStoreError::Unavailable)?;
        let (kind, component, scope_id) = scope_to_row(&stop.scope);
        tx.execute(
            "INSERT INTO kill_stops (id, scope_kind, scope_component, scope_id, reason,
                                     engaged_by, engaged_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            &[
                &id,
                &kind,
                &component,
                &scope_id,
                &stop.reason,
                &stop.engaged_by,
                &stop.engaged_at,
            ],
        )
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(id)
    }

    pub async fn lift(&self, id: i64, actor: i64, now: i64) -> Result<(), KillStoreError> {
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        tx.execute("SELECT pg_advisory_xact_lock($1)", &[&LOCK_KEY])
            .await
            .map_err(unavailable)?;
        let rows = tx
            .query(
                "SELECT id, scope_kind, scope_component, scope_id, reason, engaged_by, engaged_at,
                        lifted_by, lifted_at FROM kill_stops ORDER BY id",
                &[],
            )
            .await
            .map_err(unavailable)?;
        let mut ks =
            KillSwitch::from_stops(rows.iter().map(stop_from_row).collect::<Result<_, _>>()?);
        ks.lift(id, actor, now).map_err(KillStoreError::Rule)?;
        tx.execute(
            "UPDATE kill_stops SET lifted_by = $2, lifted_at = $3 WHERE id = $1",
            &[&id, &actor, &now],
        )
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(())
    }

    /// Decides whether work on `target` may proceed, under the stops stored now.
    /// Maps a guard refusal to the API: any engaged stop is `kill_switch_engaged`.
    pub fn guard_refusal(e: KillStoreError) -> crate::error::ApiError {
        match e {
            KillStoreError::Rule(_) => crate::error::ApiError::Stopped,
            KillStoreError::Unavailable => crate::error::ApiError::Unavailable,
        }
    }

    /// Refuses when a stop covers the component, the dataset (resolved from its code) or the unit.
    /// A dataset that does not exist yet has no id, so only global, component and unit stops apply.
    pub async fn guard(
        &self,
        component: &str,
        dataset_code: Option<&str>,
        unit: Option<i64>,
    ) -> Result<(), KillStoreError> {
        let dataset = match dataset_code {
            Some(code) => {
                let c = self
                    .db
                    .get()
                    .await
                    .map_err(|_| KillStoreError::Unavailable)?;
                c.query_opt("SELECT id FROM datasets WHERE code = $1", &[&code])
                    .await
                    .map_err(|_| KillStoreError::Unavailable)?
                    .map(|row| row.get::<_, i64>(0))
            }
            None => None,
        };
        self.check(&Target {
            component: component.to_string(),
            dataset,
            unit,
            device: None,
        })
        .await
    }

    pub async fn check(&self, target: &Target) -> Result<(), KillStoreError> {
        let ks = KillSwitch::from_stops(self.stops().await?);
        ks.check(target).map_err(KillStoreError::Rule)
    }
}
