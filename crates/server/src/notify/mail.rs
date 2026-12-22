//! Mail transport boundary (review defect M3 / G36). Phase 0 has no mail relay configured and
//! no delivery path. The only implementation refuses every send, so no message can leave the
//! system by accident. A real SMTP adapter must be added behind this trait with its own review.

use async_trait::async_trait;
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum MailError {
    #[error("no mail relay is configured; delivery is refused")]
    NoRelay,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub to: String,
    pub subject: String,
    pub body: String,
}

#[async_trait]
pub trait MailTransport: Send + Sync {
    async fn send(&self, msg: &Message) -> Result<(), MailError>;
}

/// The Phase 0 transport: always refuses. Callers must handle the refusal and record it.
pub struct NoRelay;

#[async_trait]
impl MailTransport for NoRelay {
    async fn send(&self, _msg: &Message) -> Result<(), MailError> {
        Err(MailError::NoRelay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn no_relay_refuses_every_message() {
        let m = Message {
            to: "a@example.org".into(),
            subject: "s".into(),
            body: "b".into(),
        };
        assert_eq!(NoRelay.send(&m).await, Err(MailError::NoRelay));
    }
}
