//! Length-prefixed canonical encoding of each event field.
//! Format: for each field, 4-byte big-endian length + UTF-8 bytes.
//! Fields are concatenated in a fixed order defined by the caller.

/// Encode a single string field as length-prefixed bytes.
pub fn encode_field(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let len = bytes.len() as u32;
    let mut out = Vec::with_capacity(4 + bytes.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
    out
}

/// Canonical encode an ordered list of string fields.
pub fn canonical_encode(fields: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for f in fields {
        out.extend(encode_field(f));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_vector() {
        // Fixed inputs produce fixed bytes.
        let encoded = canonical_encode(&["actor", "action", "{}"]);
        // length 5 + "actor" + length 6 + "action" + length 2 + "{}"
        assert_eq!(&encoded[0..4], &5u32.to_be_bytes());
        assert_eq!(&encoded[4..9], b"actor");
        assert_eq!(&encoded[9..13], &6u32.to_be_bytes());
        assert_eq!(&encoded[13..19], b"action");
        assert_eq!(&encoded[19..23], &2u32.to_be_bytes());
        assert_eq!(&encoded[23..25], b"{}");
    }
}
