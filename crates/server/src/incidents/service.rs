//! Incident service: validation and the lifecycle state machine. Storage sits behind
//! `IncidentStore`; a transition succeeds only from the status it expects.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Open,
    Contained,
    Closed,
}

impl Status {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(Self::Open),
            "contained" => Some(Self::Contained),
            "closed" => Some(Self::Closed),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Contained => "contained",
            Self::Closed => "closed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Incident {
    pub id: i64,
    pub title: String,
    pub severity: Severity,
    pub status: Status,
    pub owner_id: i64,
    pub opened_by: i64,
    pub containment: Option<String>,
    pub closure_evidence: Option<String>,
    pub closed_by: Option<i64>,
    pub opened_at: i64,
    pub closed_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IncidentEvent {
    pub incident_id: i64,
    pub actor_id: i64,
    pub kind: String,
    pub note: String,
    pub at: i64,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum IncidentError {
    #[error("title is required")]
    EmptyTitle,
    #[error("text is required")]
    EmptyText,
    #[error("incident not found")]
    NotFound,
    #[error("transition not allowed from {0}")]
    InvalidTransition(&'static str),
    #[error("store unavailable")]
    Unavailable,
}

#[async_trait]
pub trait IncidentStore: Send + Sync {
    async fn insert(
        &self,
        title: &str,
        severity: Severity,
        owner_id: i64,
        opened_by: i64,
        at: i64,
    ) -> Result<Incident, IncidentError>;
    async fn get(&self, id: i64) -> Result<Incident, IncidentError>;
    async fn list(&self, limit: i64) -> Result<Vec<Incident>, IncidentError>;
    /// Moves `from` to `to` only if the incident is still in `from`, and records the text and
    /// an event in the same write.
    async fn transition(
        &self,
        id: i64,
        from: Status,
        to: Status,
        actor_id: i64,
        text: &str,
        at: i64,
    ) -> Result<Incident, IncidentError>;
    async fn note(
        &self,
        id: i64,
        actor_id: i64,
        text: &str,
        at: i64,
    ) -> Result<IncidentEvent, IncidentError>;
    async fn events(&self, id: i64) -> Result<Vec<IncidentEvent>, IncidentError>;
}

fn require_text(s: &str) -> Result<&str, IncidentError> {
    let t = s.trim();
    if t.is_empty() {
        Err(IncidentError::EmptyText)
    } else {
        Ok(t)
    }
}

#[derive(Clone)]
pub struct IncidentService {
    store: Arc<dyn IncidentStore>,
}

impl IncidentService {
    pub fn new(store: Arc<dyn IncidentStore>) -> Self {
        Self { store }
    }

    pub async fn open(
        &self,
        title: &str,
        severity: Severity,
        owner_id: i64,
        opened_by: i64,
        at: i64,
    ) -> Result<Incident, IncidentError> {
        let t = title.trim();
        if t.is_empty() {
            return Err(IncidentError::EmptyTitle);
        }
        self.store
            .insert(t, severity, owner_id, opened_by, at)
            .await
    }

    pub async fn get(&self, id: i64) -> Result<Incident, IncidentError> {
        self.store.get(id).await
    }

    pub async fn list(&self, limit: i64) -> Result<Vec<Incident>, IncidentError> {
        self.store.list(limit.clamp(1, 500)).await
    }

    pub async fn events(&self, id: i64) -> Result<Vec<IncidentEvent>, IncidentError> {
        self.store.events(id).await
    }

    /// Open -> contained. Records what was done to stop the spread.
    pub async fn contain(
        &self,
        id: i64,
        actor_id: i64,
        containment: &str,
        at: i64,
    ) -> Result<Incident, IncidentError> {
        let text = require_text(containment)?;
        self.store
            .transition(id, Status::Open, Status::Contained, actor_id, text, at)
            .await
    }

    /// Contained -> closed. Closure needs containment first and recorded evidence.
    pub async fn close(
        &self,
        id: i64,
        actor_id: i64,
        evidence: &str,
        at: i64,
    ) -> Result<Incident, IncidentError> {
        let text = require_text(evidence)?;
        self.store
            .transition(id, Status::Contained, Status::Closed, actor_id, text, at)
            .await
    }

    pub async fn note(
        &self,
        id: i64,
        actor_id: i64,
        text: &str,
        at: i64,
    ) -> Result<IncidentEvent, IncidentError> {
        let text = require_text(text)?;
        self.store.note(id, actor_id, text, at).await
    }
}

/// In-memory store with the same semantics as the Postgres store. Used by unit tests.
#[derive(Default)]
pub struct MemoryIncidentStore {
    inner: Mutex<MemoryState>,
}

#[derive(Default)]
struct MemoryState {
    incidents: Vec<Incident>,
    events: Vec<IncidentEvent>,
}

fn lock(m: &Mutex<MemoryState>) -> Result<std::sync::MutexGuard<'_, MemoryState>, IncidentError> {
    m.lock().map_err(|_| IncidentError::Unavailable)
}

#[async_trait]
impl IncidentStore for MemoryIncidentStore {
    async fn insert(
        &self,
        title: &str,
        severity: Severity,
        owner_id: i64,
        opened_by: i64,
        at: i64,
    ) -> Result<Incident, IncidentError> {
        let mut s = lock(&self.inner)?;
        let id = s.incidents.len() as i64 + 1;
        let incident = Incident {
            id,
            title: title.to_string(),
            severity,
            status: Status::Open,
            owner_id,
            opened_by,
            containment: None,
            closure_evidence: None,
            closed_by: None,
            opened_at: at,
            closed_at: None,
        };
        s.events.push(IncidentEvent {
            incident_id: id,
            actor_id: opened_by,
            kind: "opened".into(),
            note: title.to_string(),
            at,
        });
        s.incidents.push(incident.clone());
        Ok(incident)
    }

    async fn get(&self, id: i64) -> Result<Incident, IncidentError> {
        let s = lock(&self.inner)?;
        s.incidents
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or(IncidentError::NotFound)
    }

    async fn list(&self, limit: i64) -> Result<Vec<Incident>, IncidentError> {
        let s = lock(&self.inner)?;
        Ok(s.incidents
            .iter()
            .rev()
            .take(limit as usize)
            .cloned()
            .collect())
    }

    async fn transition(
        &self,
        id: i64,
        from: Status,
        to: Status,
        actor_id: i64,
        text: &str,
        at: i64,
    ) -> Result<Incident, IncidentError> {
        let mut s = lock(&self.inner)?;
        let idx = s
            .incidents
            .iter()
            .position(|i| i.id == id)
            .ok_or(IncidentError::NotFound)?;
        let current = s.incidents[idx].status;
        if current != from {
            return Err(IncidentError::InvalidTransition(current.as_str()));
        }
        {
            let inc = &mut s.incidents[idx];
            inc.status = to;
            match to {
                Status::Contained => inc.containment = Some(text.to_string()),
                Status::Closed => {
                    inc.closure_evidence = Some(text.to_string());
                    inc.closed_by = Some(actor_id);
                    inc.closed_at = Some(at);
                }
                Status::Open => {}
            }
        }
        let updated = s.incidents[idx].clone();
        s.events.push(IncidentEvent {
            incident_id: id,
            actor_id,
            kind: to.as_str().into(),
            note: text.to_string(),
            at,
        });
        Ok(updated)
    }

    async fn note(
        &self,
        id: i64,
        actor_id: i64,
        text: &str,
        at: i64,
    ) -> Result<IncidentEvent, IncidentError> {
        let mut s = lock(&self.inner)?;
        if !s.incidents.iter().any(|i| i.id == id) {
            return Err(IncidentError::NotFound);
        }
        let event = IncidentEvent {
            incident_id: id,
            actor_id,
            kind: "note".into(),
            note: text.to_string(),
            at,
        };
        s.events.push(event.clone());
        Ok(event)
    }

    async fn events(&self, id: i64) -> Result<Vec<IncidentEvent>, IncidentError> {
        let s = lock(&self.inner)?;
        Ok(s.events
            .iter()
            .filter(|e| e.incident_id == id)
            .cloned()
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> IncidentService {
        IncidentService::new(Arc::new(MemoryIncidentStore::default()))
    }

    #[tokio::test]
    async fn open_contain_close_follows_the_lifecycle() {
        let s = service();
        let inc = s
            .open("Embankment seepage report", Severity::High, 2, 1, 100)
            .await
            .unwrap();
        assert_eq!(inc.status, Status::Open);

        let inc = s
            .contain(inc.id, 1, "Isolated the sensor feed", 110)
            .await
            .unwrap();
        assert_eq!(inc.status, Status::Contained);
        assert_eq!(inc.containment.as_deref(), Some("Isolated the sensor feed"));

        let inc = s
            .close(inc.id, 1, "Feed verified clean, see log 42", 120)
            .await
            .unwrap();
        assert_eq!(inc.status, Status::Closed);
        assert_eq!(inc.closed_by, Some(1));
        assert_eq!(inc.closed_at, Some(120));

        let kinds: Vec<String> = s
            .events(inc.id)
            .await
            .unwrap()
            .into_iter()
            .map(|e| e.kind)
            .collect();
        assert_eq!(kinds, vec!["opened", "contained", "closed"]);
    }

    #[tokio::test]
    async fn closing_without_containment_is_refused() {
        let s = service();
        let inc = s
            .open("Unauthorised export", Severity::Low, 2, 1, 1)
            .await
            .unwrap();
        assert_eq!(
            s.close(inc.id, 1, "evidence", 2).await,
            Err(IncidentError::InvalidTransition("open"))
        );
    }

    #[tokio::test]
    async fn containing_twice_is_refused() {
        let s = service();
        let inc = s
            .open("Login spike", Severity::Medium, 2, 1, 1)
            .await
            .unwrap();
        s.contain(inc.id, 1, "Blocked source", 2).await.unwrap();
        assert_eq!(
            s.contain(inc.id, 1, "Blocked again", 3).await,
            Err(IncidentError::InvalidTransition("contained"))
        );
    }

    #[tokio::test]
    async fn closed_incident_cannot_be_reopened_or_closed_again() {
        let s = service();
        let inc = s.open("Stale token", Severity::Low, 2, 1, 1).await.unwrap();
        s.contain(inc.id, 1, "Revoked", 2).await.unwrap();
        s.close(inc.id, 1, "Verified", 3).await.unwrap();
        assert_eq!(
            s.close(inc.id, 1, "Verified again", 4).await,
            Err(IncidentError::InvalidTransition("closed"))
        );
    }

    #[tokio::test]
    async fn blank_title_and_text_are_refused() {
        let s = service();
        assert_eq!(
            s.open("   ", Severity::Low, 2, 1, 1).await,
            Err(IncidentError::EmptyTitle)
        );
        let inc = s.open("Real title", Severity::Low, 2, 1, 1).await.unwrap();
        assert_eq!(
            s.contain(inc.id, 1, "  ", 2).await,
            Err(IncidentError::EmptyText)
        );
        assert_eq!(
            s.note(inc.id, 1, "", 2).await,
            Err(IncidentError::EmptyText)
        );
    }

    #[tokio::test]
    async fn missing_incident_is_not_found() {
        let s = service();
        assert_eq!(s.get(9).await, Err(IncidentError::NotFound));
        assert_eq!(s.note(9, 1, "hello", 1).await, Err(IncidentError::NotFound));
    }

    #[tokio::test]
    async fn notes_are_recorded_on_the_timeline() {
        let s = service();
        let inc = s
            .open("Pump fault", Severity::Medium, 2, 1, 1)
            .await
            .unwrap();
        s.note(inc.id, 2, "Engineer on site", 5).await.unwrap();
        let events = s.events(inc.id).await.unwrap();
        assert_eq!(events.last().unwrap().kind, "note");
        assert_eq!(events.last().unwrap().actor_id, 2);
    }

    #[test]
    fn severity_and_status_round_trip() {
        for s in ["low", "medium", "high", "critical"] {
            assert_eq!(Severity::parse(s).unwrap().as_str(), s);
        }
        for s in ["open", "contained", "closed"] {
            assert_eq!(Status::parse(s).unwrap().as_str(), s);
        }
        assert!(Severity::parse("urgent").is_none());
    }
}
