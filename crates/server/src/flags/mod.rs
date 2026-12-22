//! Feature flags. Keys follow the same rule the database enforces (migration 0015): lowercase
//! snake_case, and no name that could be read as a dispatch, SMS, push, webhook or send switch.
//! Shadow mode is not a flag: nothing here can enable dispatch.

use async_trait::async_trait;
use std::collections::BTreeMap;
use std::sync::Mutex;
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FlagError {
    #[error("flag key is not allowed")]
    ForbiddenKey,
    #[error("flag store unavailable")]
    Unavailable,
}

pub fn validate_flag_key(key: &str) -> Result<(), FlagError> {
    let well_formed = !key.is_empty()
        && key.len() <= 64
        && key.starts_with(|c: char| c.is_ascii_lowercase())
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !well_formed {
        return Err(FlagError::ForbiddenKey);
    }
    const FORBIDDEN: [&str; 5] = ["dispatch", "sms", "push", "webhook", "send"];
    if FORBIDDEN.iter().any(|f| key.contains(f)) {
        return Err(FlagError::ForbiddenKey);
    }
    Ok(())
}

#[async_trait]
pub trait FlagStore: Send + Sync {
    async fn set(&self, key: &str, enabled: bool, by: i64) -> Result<(), FlagError>;
    async fn get(&self, key: &str) -> Result<Option<bool>, FlagError>;
    async fn all(&self) -> Result<BTreeMap<String, bool>, FlagError>;
}

#[derive(Default)]
pub struct MemoryFlagStore {
    flags: Mutex<BTreeMap<String, bool>>,
}

#[async_trait]
impl FlagStore for MemoryFlagStore {
    async fn set(&self, key: &str, enabled: bool, _by: i64) -> Result<(), FlagError> {
        validate_flag_key(key)?;
        self.flags.lock().unwrap().insert(key.to_string(), enabled);
        Ok(())
    }
    async fn get(&self, key: &str) -> Result<Option<bool>, FlagError> {
        Ok(self.flags.lock().unwrap().get(key).copied())
    }
    async fn all(&self) -> Result<BTreeMap<String, bool>, FlagError> {
        Ok(self.flags.lock().unwrap().clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_like_keys_are_refused() {
        for k in [
            "dispatch_alerts",
            "sms_gateway",
            "enable_push",
            "webhook_on",
            "send_now",
            "Bad",
            "has space",
            "",
        ] {
            assert_eq!(validate_flag_key(k), Err(FlagError::ForbiddenKey), "{k}");
        }
        assert!(validate_flag_key("map_preview_beta").is_ok());
    }

    #[tokio::test]
    async fn memory_store_round_trip_and_refuses_dispatch() {
        let s = MemoryFlagStore::default();
        s.set("map_preview_beta", true, 1).await.unwrap();
        assert_eq!(s.get("map_preview_beta").await.unwrap(), Some(true));
        assert_eq!(
            s.set("dispatch_now", true, 1).await,
            Err(FlagError::ForbiddenKey)
        );
        assert_eq!(s.all().await.unwrap().len(), 1);
    }
}
