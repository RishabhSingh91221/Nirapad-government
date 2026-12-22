//! Correlation id generator (hex of 16 random bytes). Avoids uuid crate for toolchain compatibility.

use rand::{rngs::OsRng, RngCore};

/// Generate a new correlation id as 32-char lowercase hex.
pub fn new_correlation_id() -> String {
    let mut buf = [0u8; 16];
    OsRng.fill_bytes(&mut buf);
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
