//! Field task assignment, submission and supervisor review.

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod pg;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Assigned,
    Accepted,
    Draft,
    Submitted,
    CorrectionRequired,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: i64,
    pub unit_id: i64,
    pub assignee_id: i64,
    pub supervisor_id: i64,
    pub title: String,
    pub instructions: String,
    pub priority: String,
    pub status: TaskStatus,
    pub schema_version: i64,
    pub evidence_required: bool,
    pub due_at: Option<i64>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TaskError {
    #[error("task unavailable")]
    Unavailable,
    #[error("task not found")]
    NotFound,
    #[error("invalid task")]
    Invalid,
    #[error("task transition refused")]
    Transition,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    pub id: i64,
    pub task_id: i64,
    pub local_revision: String,
    pub server_revision: String,
    pub payload: serde_json::Value,
    pub resolution: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub id: i64,
    pub task_id: Option<i64>,
    pub observation_id: Option<i64>,
    pub content_sha256: String,
    pub capture_time: i64,
    pub accuracy_m: Option<f64>,
}

pub fn transition(status: TaskStatus, action: &str) -> Result<TaskStatus, TaskError> {
    match (status, action) {
        (TaskStatus::Assigned, "accept") => Ok(TaskStatus::Accepted),
        (TaskStatus::Assigned | TaskStatus::Accepted | TaskStatus::Draft, "draft") => {
            Ok(TaskStatus::Draft)
        }
        (TaskStatus::Draft | TaskStatus::Accepted, "submit") => Ok(TaskStatus::Submitted),
        (TaskStatus::Submitted, "request_correction") => Ok(TaskStatus::CorrectionRequired),
        (TaskStatus::CorrectionRequired | TaskStatus::Submitted, "accept_review") => {
            Ok(TaskStatus::Completed)
        }
        (_, "cancel") => Ok(TaskStatus::Cancelled),
        _ => Err(TaskError::Transition),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_state_machine() {
        assert_eq!(
            transition(TaskStatus::Assigned, "accept"),
            Ok(TaskStatus::Accepted)
        );
        assert_eq!(
            transition(TaskStatus::Accepted, "submit"),
            Ok(TaskStatus::Submitted)
        );
        assert_eq!(
            transition(TaskStatus::Submitted, "request_correction"),
            Ok(TaskStatus::CorrectionRequired)
        );
        assert_eq!(
            transition(TaskStatus::CorrectionRequired, "accept_review"),
            Ok(TaskStatus::Completed)
        );
        assert_eq!(
            transition(TaskStatus::Completed, "submit"),
            Err(TaskError::Transition)
        );
    }
}
