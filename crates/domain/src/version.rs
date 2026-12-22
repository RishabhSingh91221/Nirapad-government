//! Dotted numeric version comparison for the mobile minimum-version policy.

/// Parses "1.10.0" into numeric parts. Any non-numeric or empty part yields None.
fn parts(v: &str) -> Option<Vec<u64>> {
    if v.is_empty() {
        return None;
    }
    v.split('.')
        .map(|p| {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                None
            } else {
                p.parse::<u64>().ok()
            }
        })
        .collect()
}

/// True when `current` is at least `minimum`. Components compare numerically,
/// so "1.10.0" is newer than "1.9.0". Malformed input is never accepted.
pub fn version_at_least(current: &str, minimum: &str) -> bool {
    let (Some(c), Some(m)) = (parts(current), parts(minimum)) else {
        return false;
    };
    let len = c.len().max(m.len());
    for i in 0..len {
        let a = c.get(i).copied().unwrap_or(0);
        let b = m.get(i).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::version_at_least;

    #[test]
    fn numeric_not_lexical() {
        assert!(version_at_least("1.10.0", "1.9.0"));
        assert!(!version_at_least("1.9.0", "1.10.0"));
    }

    #[test]
    fn equal_and_padded() {
        assert!(version_at_least("2.0", "2.0.0"));
        assert!(version_at_least("2.0.0", "2"));
    }

    #[test]
    fn malformed_is_refused() {
        assert!(!version_at_least("1.x.0", "1.0.0"));
        assert!(!version_at_least("", "1.0.0"));
        assert!(!version_at_least("1..0", "1.0.0"));
        assert!(!version_at_least("1.0.0", "-1"));
    }
}
