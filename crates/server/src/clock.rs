//! Clock trait. Only HTTP layer and worker read the system clock.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

pub trait Clock: Send + Sync {
    /// Unix seconds.
    fn now_unix(&self) -> i64;
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_unix(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
}

/// Fixed clock for tests.
#[derive(Debug, Clone)]
pub struct FixedClock {
    inner: Arc<AtomicI64>,
}

impl FixedClock {
    pub fn new(unix: i64) -> Self {
        Self {
            inner: Arc::new(AtomicI64::new(unix)),
        }
    }

    pub fn set(&self, unix: i64) {
        self.inner.store(unix, Ordering::SeqCst);
    }

    pub fn advance(&self, secs: i64) {
        self.inner.fetch_add(secs, Ordering::SeqCst);
    }
}

impl Clock for FixedClock {
    fn now_unix(&self) -> i64 {
        self.inner.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_clock() {
        let c = FixedClock::new(1_700_000_000);
        assert_eq!(c.now_unix(), 1_700_000_000);
        c.advance(60);
        assert_eq!(c.now_unix(), 1_700_000_060);
    }
}
