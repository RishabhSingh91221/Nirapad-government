//! Notification recording (v8 alerting transport). Phase 0 is shadow: a valid draft is written to
//! the outbox under `notification.shadow`, whose handler completes without sending anything. There
//! is no code path here that delivers a message. The rules are in `nirapad_domain::notify`.

use nirapad_domain::notify::{self, Draft, NotifyError, Receipt};
use thiserror::Error;

use crate::outbox::store::{OutboxError, OutboxStore};

pub mod mail;

pub const TOPIC: &str = "notification.shadow";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum NotifyServiceError {
    #[error("notification rule: {0}")]
    Rule(NotifyError),
    #[error("store unavailable")]
    Unavailable,
}

/// Validate and record a draft. The only result is `Receipt::Recorded`.
pub async fn record(
    outbox: &dyn OutboxStore,
    draft: &Draft,
    now: i64,
) -> Result<Receipt, NotifyServiceError> {
    let receipt = notify::record(draft).map_err(NotifyServiceError::Rule)?;
    let payload = serde_json::json!({
        "channel": format!("{:?}", draft.channel).to_lowercase(),
        "recipient_ref": draft.recipient_ref,
        "template_key": draft.template_key,
        "subject_ref": draft.subject_ref,
        "mode": "shadow",
    })
    .to_string();
    outbox
        .enqueue(TOPIC, &payload, now)
        .await
        .map_err(|_: OutboxError| NotifyServiceError::Unavailable)?;
    Ok(receipt)
}
