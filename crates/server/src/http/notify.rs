//! Notification recording handler. Phase 0: the response says the draft was recorded, and the
//! shadow banner says nothing was sent.

use axum::{Extension, Json};
use nirapad_domain::notify::{Channel, Draft, NotifyError};
use serde::Deserialize;
use std::sync::Arc;

use crate::clock::Clock;
use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::notify::{self, NotifyServiceError};
use crate::outbox::store::OutboxStore;

#[derive(Clone)]
pub struct NotifyState {
    pub outbox: Arc<dyn OutboxStore>,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Deserialize)]
pub struct DraftBody {
    pub channel: String,
    pub recipient_ref: String,
    pub template_key: String,
    pub subject_ref: String,
}

pub async fn record(
    Extension(state): Extension<NotifyState>,
    Json(body): Json<DraftBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let channel = match body.channel.as_str() {
        "sms" => Channel::Sms,
        "email" => Channel::Email,
        "push" => Channel::Push,
        "voice" => Channel::Voice,
        _ => return Err(ApiError::BadRequest("channel is not recognised".into())),
    };
    let draft = Draft {
        channel,
        recipient_ref: body.recipient_ref,
        template_key: body.template_key,
        subject_ref: body.subject_ref,
    };
    let now = state.clock.now_unix();
    notify::record(&*state.outbox, &draft, now)
        .await
        .map_err(|e| match e {
            NotifyServiceError::Rule(NotifyError::BadRecipient) => ApiError::BadRequest(
                "recipient must be an opaque reference, not a contact address".into(),
            ),
            NotifyServiceError::Rule(err) => ApiError::BadRequest(err.to_string()),
            NotifyServiceError::Unavailable => ApiError::Unavailable,
        })?;
    Ok(Json(
        serde_json::json!({ "receipt": "recorded", "shadow": shadow_banner() }),
    ))
}
