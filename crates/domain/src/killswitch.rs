//! Kill switch and scoped emergency stop (architecture v8 sections 3.16 and 10.2; v7 gap G33).
//!
//! Pure rules. A stop pauses one kind of work over a scope: everything, one component, one
//! dataset, one unit, or one device. Rules:
//! - Engaging a stop needs a positive actor and a reason. Each engagement is recorded.
//! - A stop is lifted by a different person from the one who engaged it. Nobody lifts their own
//!   stop.
//! - Stops are never deleted. A lifted stop keeps its record, with who lifted it and when.
//! - A target matches a stop only when the stop's scope covers it.
//! - Work whose component is `dispatch` is refused whatever stops exist. Phase 0 is shadow mode,
//!   so no stop can ever be the reason a dispatch is allowed; the refusal is unconditional.

use thiserror::Error;

/// The work an action touches. Unused identifiers stay `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub component: String,
    pub dataset: Option<i64>,
    pub unit: Option<i64>,
    pub device: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopScope {
    Global,
    Component(String),
    Dataset(i64),
    Unit(i64),
    Device(i64),
}

impl StopScope {
    fn covers(&self, t: &Target) -> bool {
        match self {
            StopScope::Global => true,
            StopScope::Component(c) => &t.component == c,
            StopScope::Dataset(d) => t.dataset == Some(*d),
            StopScope::Unit(u) => t.unit == Some(*u),
            StopScope::Device(d) => t.device == Some(*d),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub id: i64,
    pub scope: StopScope,
    pub reason: String,
    pub engaged_by: i64,
    pub engaged_at: i64,
    pub lifted_by: Option<i64>,
    pub lifted_at: Option<i64>,
}

impl Stop {
    pub fn is_active(&self) -> bool {
        self.lifted_at.is_none()
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum KillSwitchError {
    #[error("actor id must be positive")]
    InvalidActor,
    #[error("a stop needs a reason")]
    ReasonRequired,
    #[error("no stop with id {0}")]
    NotFound(i64),
    #[error("the stop is already lifted")]
    AlreadyLifted,
    #[error("the person who engaged a stop cannot lift it")]
    SelfLift,
    #[error("dispatch is not permitted in Phase 0, whatever the stop state")]
    DispatchNotPermitted,
    #[error("blocked by stop {0}")]
    Blocked(i64),
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct KillSwitch {
    stops: Vec<Stop>,
}

impl KillSwitch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Rebuilds the switch from stored stops. Ids come from storage and are kept as they are.
    pub fn from_stops(stops: Vec<Stop>) -> Self {
        Self { stops }
    }

    /// The id the next engagement receives: one past the largest id held.
    pub fn next_id(&self) -> i64 {
        self.stops.iter().map(|s| s.id).max().unwrap_or(0) + 1
    }

    /// Engages a stop over `scope`. Returns its id.
    pub fn engage(
        &mut self,
        scope: StopScope,
        actor: i64,
        reason: &str,
        now: i64,
    ) -> Result<i64, KillSwitchError> {
        if actor <= 0 {
            return Err(KillSwitchError::InvalidActor);
        }
        if reason.trim().is_empty() {
            return Err(KillSwitchError::ReasonRequired);
        }
        let id = self.next_id();
        self.stops.push(Stop {
            id,
            scope,
            reason: reason.trim().to_string(),
            engaged_by: actor,
            engaged_at: now,
            lifted_by: None,
            lifted_at: None,
        });
        Ok(id)
    }

    /// Lifts a stop. A different person must lift it from the one who engaged it.
    pub fn lift(&mut self, id: i64, actor: i64, now: i64) -> Result<(), KillSwitchError> {
        if actor <= 0 {
            return Err(KillSwitchError::InvalidActor);
        }
        let stop = self
            .stops
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(KillSwitchError::NotFound(id))?;
        if !stop.is_active() {
            return Err(KillSwitchError::AlreadyLifted);
        }
        if stop.engaged_by == actor {
            return Err(KillSwitchError::SelfLift);
        }
        stop.lifted_by = Some(actor);
        stop.lifted_at = Some(now);
        Ok(())
    }

    /// Decides whether work on `target` may proceed.
    pub fn check(&self, target: &Target) -> Result<(), KillSwitchError> {
        if target.component == "dispatch" {
            return Err(KillSwitchError::DispatchNotPermitted);
        }
        match self
            .stops
            .iter()
            .find(|s| s.is_active() && s.scope.covers(target))
        {
            Some(stop) => Err(KillSwitchError::Blocked(stop.id)),
            None => Ok(()),
        }
    }

    /// Every stop, active or lifted, in the order engaged. Nothing is removed.
    pub fn stops(&self) -> &[Stop] {
        &self.stops
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(component: &str) -> Target {
        Target {
            component: component.into(),
            dataset: None,
            unit: None,
            device: None,
        }
    }

    #[test]
    fn global_stop_blocks_every_component() {
        let mut k = KillSwitch::new();
        let id = k.engage(StopScope::Global, 1, "incident 7", 100).unwrap();
        assert_eq!(
            k.check(&target("uploads")),
            Err(KillSwitchError::Blocked(id))
        );
        assert_eq!(
            k.check(&target("connectors")),
            Err(KillSwitchError::Blocked(id))
        );
    }

    #[test]
    fn component_stop_blocks_only_that_component() {
        let mut k = KillSwitch::new();
        let id = k
            .engage(StopScope::Component("uploads".into()), 1, "bad feed", 100)
            .unwrap();
        assert_eq!(
            k.check(&target("uploads")),
            Err(KillSwitchError::Blocked(id))
        );
        assert_eq!(k.check(&target("maps")), Ok(()));
    }

    #[test]
    fn dataset_unit_and_device_scopes_match_only_their_target() {
        let mut k = KillSwitch::new();
        let d = k
            .engage(StopScope::Dataset(5), 1, "quarantine", 100)
            .unwrap();
        let u = k
            .engage(StopScope::Unit(9), 1, "boundary change", 100)
            .unwrap();
        let v = k
            .engage(StopScope::Device(3), 1, "lost device", 100)
            .unwrap();
        let on_dataset = Target {
            component: "publish".into(),
            dataset: Some(5),
            unit: None,
            device: None,
        };
        let on_unit = Target {
            component: "maps".into(),
            dataset: None,
            unit: Some(9),
            device: None,
        };
        let on_device = Target {
            component: "sync".into(),
            dataset: None,
            unit: None,
            device: Some(3),
        };
        assert_eq!(k.check(&on_dataset), Err(KillSwitchError::Blocked(d)));
        assert_eq!(k.check(&on_unit), Err(KillSwitchError::Blocked(u)));
        assert_eq!(k.check(&on_device), Err(KillSwitchError::Blocked(v)));
        let other = Target {
            component: "publish".into(),
            dataset: Some(6),
            unit: Some(1),
            device: Some(2),
        };
        assert_eq!(k.check(&other), Ok(()));
    }

    #[test]
    fn engaging_needs_actor_and_reason() {
        let mut k = KillSwitch::new();
        assert_eq!(
            k.engage(StopScope::Global, 0, "x", 1),
            Err(KillSwitchError::InvalidActor)
        );
        assert_eq!(
            k.engage(StopScope::Global, 1, "   ", 1),
            Err(KillSwitchError::ReasonRequired)
        );
        assert!(k.stops().is_empty());
    }

    #[test]
    fn nobody_lifts_their_own_stop() {
        let mut k = KillSwitch::new();
        let id = k.engage(StopScope::Global, 1, "incident", 100).unwrap();
        assert_eq!(k.lift(id, 1, 200), Err(KillSwitchError::SelfLift));
        assert!(k.check(&target("uploads")).is_err());
    }

    #[test]
    fn another_person_lifts_and_the_record_is_kept() {
        let mut k = KillSwitch::new();
        let id = k.engage(StopScope::Global, 1, "incident", 100).unwrap();
        k.lift(id, 2, 200).unwrap();
        assert_eq!(k.check(&target("uploads")), Ok(()));
        let stop = &k.stops()[0];
        assert_eq!(stop.lifted_by, Some(2));
        assert_eq!(stop.lifted_at, Some(200));
        assert_eq!(stop.engaged_by, 1, "engagement record is kept");
        assert_eq!(k.lift(id, 3, 300), Err(KillSwitchError::AlreadyLifted));
    }

    #[test]
    fn unknown_stop_cannot_be_lifted() {
        let mut k = KillSwitch::new();
        assert_eq!(k.lift(42, 2, 200), Err(KillSwitchError::NotFound(42)));
    }

    #[test]
    fn dispatch_is_refused_whatever_the_stops() {
        let k = KillSwitch::new();
        assert_eq!(
            k.check(&target("dispatch")),
            Err(KillSwitchError::DispatchNotPermitted)
        );
    }
}
