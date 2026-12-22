//! Media intake: size limit, magic-byte check against the declared type, EXIF/metadata
//! stripping for JPEG and PNG. The declared content type is never trusted on its own.

use sha2::{Digest, Sha256};

pub const MAX_BYTES: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Jpeg,
    Png,
}

impl MediaKind {
    pub fn content_type(self) -> &'static str {
        match self {
            MediaKind::Jpeg => "image/jpeg",
            MediaKind::Png => "image/png",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MediaError {
    #[error("file exceeds 5 MiB")]
    TooLarge,
    #[error("file is not a supported image")]
    Unsupported,
    #[error("content does not match the declared type")]
    TypeMismatch,
    #[error("malformed image structure")]
    Malformed,
}

/// Identifies the format from the leading bytes only. The name and declared type are ignored.
pub fn sniff(bytes: &[u8]) -> Option<MediaKind> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(MediaKind::Jpeg);
    }
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some(MediaKind::Png);
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Validated {
    pub kind: MediaKind,
    pub bytes: Vec<u8>,
    pub sha256: String,
    pub stripped_bytes: usize,
}

/// Full intake check. `declared` is what the client claims; it must match the sniffed kind.
pub fn validate(bytes: &[u8], declared: &str) -> Result<Validated, MediaError> {
    if bytes.len() > MAX_BYTES {
        return Err(MediaError::TooLarge);
    }
    let kind = sniff(bytes).ok_or(MediaError::Unsupported)?;
    if declared != kind.content_type() {
        return Err(MediaError::TypeMismatch);
    }
    let stripped = match kind {
        MediaKind::Jpeg => strip_jpeg(bytes)?,
        MediaKind::Png => strip_png(bytes)?,
    };
    Ok(Validated {
        kind,
        sha256: hex::encode(Sha256::digest(&stripped)),
        stripped_bytes: bytes.len() - stripped.len(),
        bytes: stripped,
    })
}

/// Removes APP1..APP15 (EXIF, XMP, ICC, vendor data) and COM segments. Keeps SOI, APP0 (JFIF)
/// and all image data from the start-of-scan marker onward.
pub fn strip_jpeg(input: &[u8]) -> Result<Vec<u8>, MediaError> {
    if input.len() < 4 || input[0] != 0xFF || input[1] != 0xD8 {
        return Err(MediaError::Malformed);
    }
    let mut out = vec![0xFF, 0xD8];
    let mut i = 2;
    loop {
        if i + 1 >= input.len() || input[i] != 0xFF {
            return Err(MediaError::Malformed);
        }
        let marker = input[i + 1];
        if marker == 0xFF {
            i += 1; // fill byte
            continue;
        }
        if marker == 0xD9 {
            out.extend_from_slice(&input[i..i + 2]);
            return Ok(out);
        }
        if marker == 0xDA {
            // Start of scan: the rest is entropy-coded data ending with EOI; copy it verbatim.
            out.extend_from_slice(&input[i..]);
            return Ok(out);
        }
        if i + 4 > input.len() {
            return Err(MediaError::Malformed);
        }
        let len = u16::from_be_bytes([input[i + 2], input[i + 3]]) as usize;
        if len < 2 || i + 2 + len > input.len() {
            return Err(MediaError::Malformed);
        }
        let seg = &input[i..i + 2 + len];
        let drop = (0xE1..=0xEF).contains(&marker) || marker == 0xFE;
        if !drop {
            out.extend_from_slice(seg);
        }
        i += 2 + len;
    }
}

/// Removes textual and EXIF chunks from a PNG. Critical chunks and other ancillary chunks stay.
pub fn strip_png(input: &[u8]) -> Result<Vec<u8>, MediaError> {
    if input.len() < 8 || input[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Err(MediaError::Malformed);
    }
    let mut out = input[..8].to_vec();
    let mut i = 8;
    while i < input.len() {
        if i + 12 > input.len() {
            return Err(MediaError::Malformed);
        }
        let len = u32::from_be_bytes([input[i], input[i + 1], input[i + 2], input[i + 3]]) as usize;
        let total = 12usize.checked_add(len).ok_or(MediaError::Malformed)?;
        if i + total > input.len() {
            return Err(MediaError::Malformed);
        }
        let ty = &input[i + 4..i + 8];
        let drop = matches!(ty, b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt");
        if !drop {
            out.extend_from_slice(&input[i..i + total]);
        }
        i += total;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg_with_exif() -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8];
        // APP0 JFIF
        v.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x04, b'J', b'F']);
        // APP1 EXIF carrying a GPS-like marker string
        let payload = b"Exif\0\0GPS-SECRET-LOCATION";
        v.extend_from_slice(&[0xFF, 0xE1]);
        v.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        v.extend_from_slice(payload);
        // Start of scan and image data, then EOI
        v.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0x11, 0x22, 0x33]);
        v.extend_from_slice(&[0xFF, 0xD9]);
        v
    }

    fn png_with_text() -> Vec<u8> {
        fn chunk(ty: &[u8; 4], data: &[u8]) -> Vec<u8> {
            let mut c = (data.len() as u32).to_be_bytes().to_vec();
            c.extend_from_slice(ty);
            c.extend_from_slice(data);
            c.extend_from_slice(&[0, 0, 0, 0]); // CRC is not checked by the stripper
            c
        }
        let mut v = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        v.extend(chunk(b"IHDR", &[0; 13]));
        v.extend(chunk(b"eXIf", b"GPS-SECRET-LOCATION"));
        v.extend(chunk(b"tEXt", b"Author\0someone"));
        v.extend(chunk(b"IDAT", &[1, 2, 3]));
        v.extend(chunk(b"IEND", &[]));
        v
    }

    #[test]
    fn file_that_lies_about_its_type_is_refused() {
        // PNG bytes declared as JPEG.
        assert_eq!(
            validate(&png_with_text(), "image/jpeg").unwrap_err(),
            MediaError::TypeMismatch
        );
        // Text declared as an image.
        assert_eq!(
            validate(b"hello world", "image/png").unwrap_err(),
            MediaError::Unsupported
        );
    }

    #[test]
    fn jpeg_exif_is_stripped_and_image_data_kept() {
        let raw = jpeg_with_exif();
        let v = validate(&raw, "image/jpeg").unwrap();
        assert_eq!(v.kind, MediaKind::Jpeg);
        assert!(
            !v.bytes.windows(3).any(|w| w == b"GPS"),
            "EXIF payload must be gone"
        );
        assert!(
            v.bytes.windows(3).any(|w| w == [0x11, 0x22, 0x33]),
            "scan data kept"
        );
        assert!(v.bytes.windows(2).any(|w| w == [0xFF, 0xE0]), "APP0 kept");
        assert!(v.stripped_bytes > 0);
    }

    #[test]
    fn png_text_chunks_are_stripped() {
        let raw = png_with_text();
        let v = validate(&raw, "image/png").unwrap();
        assert!(!v.bytes.windows(3).any(|w| w == b"GPS"));
        assert!(!v.bytes.windows(6).any(|w| w == b"Author"));
        assert!(v.bytes.windows(4).any(|w| w == b"IDAT"));
    }

    #[test]
    fn size_limit_is_enforced() {
        let mut big = vec![0xFF, 0xD8, 0xFF];
        big.resize(MAX_BYTES + 1, 0);
        assert_eq!(
            validate(&big, "image/jpeg").unwrap_err(),
            MediaError::TooLarge
        );
    }
}
