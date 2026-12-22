//! Notification drafts and receipts (v8 alerting transport). Pure rules.
//!
//! Phase 0 is shadow mode: a notification is recorded and never sent. The receipt type has one
//! variant, so no code path can report that a message left the system. A draft carries opaque
//! references only. A phone number, e-mail address or other contact detail is refused, so contact
//! data never enters the recorded draft.

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Sms,
    Email,
    Push,
    Voice,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub channel: Channel,
    /// Opaque reference such as `unit:12` or `device:7`. Never a contact address.
    pub recipient_ref: String,
    /// Message template key, a lowercase identifier.
    pub template_key: String,
    /// The alert or dataset this notification concerns, as an opaque reference.
    pub subject_ref: String,
}

/// The only outcome Phase 0 can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receipt {
    Recorded,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum NotifyError {
    #[error("recipient must be an opaque reference (kind:number), not a contact address")]
    BadRecipient,
    #[error("template key must be a lowercase identifier")]
    BadTemplate,
    #[error("subject reference must be an opaque reference (kind:number)")]
    BadSubject,
}

fn is_opaque_ref(s: &str) -> bool {
    let Some((kind, id)) = s.split_once(':') else {
        return false;
    };
    let kind_ok = !kind.is_empty() && kind.chars().all(|c| c.is_ascii_lowercase());
    let id_ok = !id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit());
    kind_ok && id_ok
}

pub fn validate(d: &Draft) -> Result<(), NotifyError> {
    if !is_opaque_ref(&d.recipient_ref) {
        return Err(NotifyError::BadRecipient);
    }
    let t = &d.template_key;
    let template_ok = !t.is_empty()
        && t.len() <= 64
        && t.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.');
    if !template_ok {
        return Err(NotifyError::BadTemplate);
    }
    if !is_opaque_ref(&d.subject_ref) {
        return Err(NotifyError::BadSubject);
    }
    Ok(())
}

/// Phase 0 disposition: every valid draft is recorded and none is dispatched.
pub fn record(d: &Draft) -> Result<Receipt, NotifyError> {
    validate(d)?;
    Ok(Receipt::Recorded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> Draft {
        Draft {
            channel: Channel::Sms,
            recipient_ref: "unit:12".to_string(),
            template_key: "warning.issued".to_string(),
            subject_ref: "alert:44".to_string(),
        }
    }

    #[test]
    fn valid_draft_is_recorded_only() {
        assert_eq!(record(&draft()), Ok(Receipt::Recorded));
        // Exhaustive: the receipt has no other outcome.
        match record(&draft()).expect("recorded") {
            Receipt::Recorded => {}
        }
    }

    #[test]
    fn contact_addresses_are_refused() {
        for bad in [
            "+919876543210",
            "ops@example.org",
            "unit:12@x",
            "unit:",
            "12",
        ] {
            let mut d = draft();
            d.recipient_ref = bad.to_string();
            assert_eq!(validate(&d), Err(NotifyError::BadRecipient), "{bad}");
        }
    }

    #[test]
    fn template_and_subject_are_checked() {
        let mut d = draft();
        d.template_key = "Warning Issued".to_string();
        assert_eq!(validate(&d), Err(NotifyError::BadTemplate));
        let mut d = draft();
        d.subject_ref = "alert".to_string();
        assert_eq!(validate(&d), Err(NotifyError::BadSubject));
    }
}
