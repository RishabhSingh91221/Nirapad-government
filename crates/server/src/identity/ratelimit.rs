//! Per-account and per-address sliding window rate limit.

use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug)]
pub struct SlidingWindow {
    /// account_key / addr -> timestamps of attempts (unix secs)
    inner: Mutex<HashMap<String, Vec<i64>>>,
    window_secs: i64,
    max_attempts: usize,
}

impl SlidingWindow {
    pub fn new(window_secs: i64, max_attempts: usize) -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
            window_secs,
            max_attempts,
        }
    }

    /// Returns true if the attempt is allowed (and records it).
    pub fn allow(&self, key: &str, now: i64) -> bool {
        let mut map = self.inner.lock().expect("rate limit lock");
        let entry = map.entry(key.to_string()).or_default();
        entry.retain(|&t| now - t < self.window_secs);
        if entry.len() >= self.max_attempts {
            return false;
        }
        entry.push(now);
        true
    }

    pub fn clear(&self, key: &str) {
        let mut map = self.inner.lock().expect("rate limit lock");
        map.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold() {
        let w = SlidingWindow::new(60, 3);
        assert!(w.allow("a", 1000));
        assert!(w.allow("a", 1001));
        assert!(w.allow("a", 1002));
        assert!(!w.allow("a", 1003)); // 4th refused
                                      // After window
        assert!(w.allow("a", 1070));
    }
}
