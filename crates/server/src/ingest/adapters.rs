//! API adapter contract for external data sources (spec 6.1: authenticated, idempotent, with a
//! source contract and a retry policy). No adapter is enabled by default, and enabling one takes
//! an explicit configuration entry. This build contains no live source and makes no network call.
//! A live adapter implements `SourceCall` once its source, licence and credentials are approved
//! (spec section 17, external items).

use std::collections::HashSet;

use sha2::{Digest, Sha256};

/// What a source promises: which dataset it feeds, how often it updates, and how many attempts
/// a fetch may make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceContract {
    pub name: &'static str,
    pub dataset_code: &'static str,
    pub update_interval_secs: i64,
    pub max_attempts: u32,
}

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum AdapterError {
    #[error("adapter is not enabled")]
    Disabled,
    #[error("source request failed")]
    Transport,
    #[error("source response refused")]
    Refused,
    #[error("attempts exhausted")]
    Exhausted,
}

/// One request to a source. Implemented by live adapters; tests use a scripted double.
pub trait SourceCall {
    fn fetch(&self) -> Result<Vec<u8>, AdapterError>;
}

/// Names from a comma-separated configuration value that match a known contract. Empty input
/// enables nothing; unknown names are ignored, so a typo cannot enable a source by accident.
pub fn enabled_from_config(list: &str, known: &[SourceContract]) -> HashSet<&'static str> {
    list.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .filter_map(|name| known.iter().find(|c| c.name == name).map(|c| c.name))
        .collect()
}

/// Idempotency key for one fetched payload. The same source, dataset and bytes always give the
/// same key, so a retried import cannot create a second upload of the same content.
pub fn idempotency_key(source: &str, dataset_code: &str, payload: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(source.as_bytes());
    hasher.update([0u8]);
    hasher.update(dataset_code.as_bytes());
    hasher.update([0u8]);
    hasher.update(payload);
    hex::encode(hasher.finalize())
}

/// Fetches from a source. Disabled adapters never call the source. Only transport failures are
/// retried, up to the contract's attempt limit; a refused response is final.
pub fn fetch_with_retries(
    enabled: bool,
    contract: &SourceContract,
    call: &dyn SourceCall,
) -> Result<Vec<u8>, AdapterError> {
    if !enabled {
        return Err(AdapterError::Disabled);
    }
    for _ in 0..contract.max_attempts.max(1) {
        match call.fetch() {
            Ok(bytes) => return Ok(bytes),
            Err(AdapterError::Transport) => continue,
            Err(other) => return Err(other),
        }
    }
    Err(AdapterError::Exhausted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn contract(max_attempts: u32) -> SourceContract {
        SourceContract {
            name: "rain_gauge_feed",
            dataset_code: "water_level_readings",
            update_interval_secs: 3_600,
            max_attempts,
        }
    }

    /// Returns the scripted results in order and counts calls.
    struct Scripted {
        results: Vec<Result<Vec<u8>, AdapterError>>,
        calls: Cell<usize>,
    }

    impl SourceCall for Scripted {
        fn fetch(&self) -> Result<Vec<u8>, AdapterError> {
            let n = self.calls.get();
            self.calls.set(n + 1);
            self.results
                .get(n)
                .cloned()
                .unwrap_or(Err(AdapterError::Transport))
        }
    }

    #[test]
    fn nothing_is_enabled_by_default() {
        let known = [contract(3)];
        assert!(enabled_from_config("", &known).is_empty());
        assert!(enabled_from_config("  ,  ", &known).is_empty());
    }

    #[test]
    fn only_known_names_are_enabled() {
        let known = [contract(3)];
        let enabled = enabled_from_config("rain_gauge_feed, typo_feed", &known);
        assert_eq!(enabled.len(), 1);
        assert!(enabled.contains("rain_gauge_feed"));
    }

    #[test]
    fn disabled_adapter_never_calls_the_source() {
        let call = Scripted {
            results: vec![Ok(vec![1])],
            calls: Cell::new(0),
        };
        assert_eq!(
            fetch_with_retries(false, &contract(3), &call),
            Err(AdapterError::Disabled)
        );
        assert_eq!(call.calls.get(), 0);
    }

    #[test]
    fn transport_failures_are_retried_then_succeed() {
        let call = Scripted {
            results: vec![Err(AdapterError::Transport), Ok(b"data".to_vec())],
            calls: Cell::new(0),
        };
        assert_eq!(
            fetch_with_retries(true, &contract(3), &call),
            Ok(b"data".to_vec())
        );
        assert_eq!(call.calls.get(), 2);
    }

    #[test]
    fn refused_response_is_not_retried() {
        let call = Scripted {
            results: vec![Err(AdapterError::Refused), Ok(b"never".to_vec())],
            calls: Cell::new(0),
        };
        assert_eq!(
            fetch_with_retries(true, &contract(3), &call),
            Err(AdapterError::Refused)
        );
        assert_eq!(call.calls.get(), 1);
    }

    #[test]
    fn attempts_are_bounded_by_the_contract() {
        let call = Scripted {
            results: vec![Err(AdapterError::Transport); 10],
            calls: Cell::new(0),
        };
        assert_eq!(
            fetch_with_retries(true, &contract(2), &call),
            Err(AdapterError::Exhausted)
        );
        assert_eq!(call.calls.get(), 2);
    }

    #[test]
    fn idempotency_key_is_stable_and_separates_sources() {
        let a = idempotency_key("feed_a", "water_level_readings", b"same bytes");
        assert_eq!(
            a,
            idempotency_key("feed_a", "water_level_readings", b"same bytes")
        );
        assert_ne!(
            a,
            idempotency_key("feed_b", "water_level_readings", b"same bytes")
        );
        assert_ne!(
            a,
            idempotency_key("feed_a", "water_level_readings", b"other bytes")
        );
        // Field boundaries matter: ("ab","c") and ("a","bc") must not collide.
        assert_ne!(
            idempotency_key("ab", "c", b""),
            idempotency_key("a", "bc", b"")
        );
    }
}
