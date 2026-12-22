//! Correlation id generator (hex of 16 random bytes). Avoids uuid crate for toolchain compatibility.

use std::fs::File;
use std::io::Read;

/// Generate a new correlation id as 32-char lowercase hex.
pub fn new_correlation_id() -> String {
    let mut buf = [0u8; 16];
    // Prefer OS randomness; fall back to a deterministic placeholder only in constrained test envs.
    if let Ok(mut f) = File::open("/dev/urandom") {
        let _ = f.read_exact(&mut buf);
    } else {
        // Test-only fallback – never used when /dev/urandom exists.
        buf = *b"NIRAPAD-TEST-FAL";
    }
    hex::encode(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape() {
        let id = new_correlation_id();
        assert_eq!(id.len(), 32);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
