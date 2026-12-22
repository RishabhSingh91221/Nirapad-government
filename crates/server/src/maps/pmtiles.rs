//! PMTiles v3 writer for NAKSHA map packages. Tile data is stored uncompressed. The metadata
//! carries the SHA-256 of the tile data and an expiry time, so a client can verify and retire
//! the file. Layout follows the PMTiles v3 specification.

use sha2::{Digest, Sha256};

pub const HEADER_LEN: usize = 127;

#[derive(Debug, Clone)]
pub struct Tile {
    pub z: u8,
    pub x: u32,
    pub y: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct PackageMeta {
    pub package_id: String,
    pub expires_at_unix: i64,
}

/// Hilbert-curve tile id, as defined by PMTiles.
pub fn tile_id(z: u8, x: u32, y: u32) -> u64 {
    let n: u64 = 1u64 << z;
    let base: u64 = (0..z as u32).map(|i| 4u64.pow(i)).sum();
    let (mut x, mut y) = (x as u64, y as u64);
    let mut d: u64 = 0;
    let mut s = n / 2;
    while s > 0 {
        let rx = u64::from((x & s) > 0);
        let ry = u64::from((y & s) > 0);
        d += s * s * ((3 * rx) ^ ry);
        if ry == 0 {
            if rx == 1 {
                x = n - 1 - x;
                y = n - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    base + d
}

fn varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn i32_e7(deg: f64) -> i32 {
    (deg * 1e7).round() as i32
}

/// Builds a single-file PMTiles archive. Tiles are sorted by id; bounds are (min_lon, min_lat,
/// max_lon, max_lat) in degrees.
pub fn build(tiles: &[Tile], meta: &PackageMeta, bounds: (f64, f64, f64, f64)) -> Vec<u8> {
    let mut entries: Vec<(u64, &Tile)> =
        tiles.iter().map(|t| (tile_id(t.z, t.x, t.y), t)).collect();
    entries.sort_by_key(|(id, _)| *id);

    // Tile data section, and directory entries that point into it.
    let mut data = Vec::new();
    let mut dir_entries: Vec<(u64, u64, u64, u64)> = Vec::new(); // (id, offset, length, run)
    for (id, t) in &entries {
        let offset = data.len() as u64;
        data.extend_from_slice(&t.data);
        dir_entries.push((*id, offset, t.data.len() as u64, 1));
    }

    // Root directory: count, then delta ids, run lengths, lengths, and offsets (0 = contiguous).
    let mut root = Vec::new();
    varint(&mut root, dir_entries.len() as u64);
    let mut last_id = 0u64;
    for (i, (id, offset, length, run)) in dir_entries.iter().enumerate() {
        varint(&mut root, id - last_id);
        varint(&mut root, *run);
        varint(&mut root, *length);
        let contiguous = i > 0 && {
            let (_, po, pl, _) = dir_entries[i - 1];
            *offset == po + pl
        };
        varint(&mut root, if contiguous { 0 } else { offset + 1 });
        last_id = *id;
    }

    let metadata = serde_json::json!({
        "package_id": meta.package_id,
        "expires_at_unix": meta.expires_at_unix,
        "tile_count": tiles.len(),
        "data_sha256": hex::encode(Sha256::digest(&data)),
        "format": "pmtiles-v3",
    })
    .to_string()
    .into_bytes();

    let root_off = HEADER_LEN as u64;
    let meta_off = root_off + root.len() as u64;
    let data_off = meta_off + metadata.len() as u64;

    let (min_zoom, max_zoom) = tiles
        .iter()
        .fold((u8::MAX, 0u8), |(lo, hi), t| (lo.min(t.z), hi.max(t.z)));
    let (min_zoom, max_zoom) = if tiles.is_empty() {
        (0, 0)
    } else {
        (min_zoom, max_zoom)
    };
    let (min_lon, min_lat, max_lon, max_lat) = bounds;
    let n = dir_entries.len() as u64;

    let mut h = Vec::with_capacity(HEADER_LEN);
    h.extend_from_slice(b"PMTiles");
    h.push(3);
    h.extend_from_slice(&root_off.to_le_bytes());
    h.extend_from_slice(&(root.len() as u64).to_le_bytes());
    h.extend_from_slice(&meta_off.to_le_bytes());
    h.extend_from_slice(&(metadata.len() as u64).to_le_bytes());
    h.extend_from_slice(&0u64.to_le_bytes()); // leaf directories offset
    h.extend_from_slice(&0u64.to_le_bytes()); // leaf directories length
    h.extend_from_slice(&data_off.to_le_bytes());
    h.extend_from_slice(&(data.len() as u64).to_le_bytes());
    h.extend_from_slice(&n.to_le_bytes()); // addressed tiles
    h.extend_from_slice(&n.to_le_bytes()); // tile entries
    h.extend_from_slice(&n.to_le_bytes()); // tile contents
    h.push(1); // clustered
    h.push(1); // internal compression: none
    h.push(1); // tile compression: none
    h.push(0); // tile type: unknown (no claim about the format)
    h.push(min_zoom);
    h.push(max_zoom);
    h.extend_from_slice(&i32_e7(min_lon).to_le_bytes());
    h.extend_from_slice(&i32_e7(min_lat).to_le_bytes());
    h.extend_from_slice(&i32_e7(max_lon).to_le_bytes());
    h.extend_from_slice(&i32_e7(max_lat).to_le_bytes());
    h.push(min_zoom);
    h.extend_from_slice(&i32_e7((min_lon + max_lon) / 2.0).to_le_bytes());
    h.extend_from_slice(&i32_e7((min_lat + max_lat) / 2.0).to_le_bytes());
    assert_eq!(h.len(), HEADER_LEN);

    let mut out = h;
    out.extend_from_slice(&root);
    out.extend_from_slice(&metadata);
    out.extend_from_slice(&data);
    out
}

/// Reads back the parts a client checks: the header magic, version, and offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub version: u8,
    pub root_len: u64,
    pub meta_len: u64,
    pub data_len: u64,
    pub tile_entries: u64,
}

pub fn parse_header(bytes: &[u8]) -> Option<Parsed> {
    if bytes.len() < HEADER_LEN || &bytes[..7] != b"PMTiles" {
        return None;
    }
    let u64_at = |o: usize| u64::from_le_bytes(bytes[o..o + 8].try_into().unwrap());
    Some(Parsed {
        version: bytes[7],
        root_len: u64_at(16),
        meta_len: u64_at(32),
        data_len: u64_at(64),
        tile_entries: u64_at(80),
    })
}

/// Verifies a built archive: the tile data checksum in the metadata matches the data section.
pub fn verify_checksum(bytes: &[u8]) -> Result<(), String> {
    let p = parse_header(bytes).ok_or("not a PMTiles archive")?;
    let meta_off = (HEADER_LEN as u64 + p.root_len) as usize;
    let meta_end = meta_off + p.meta_len as usize;
    let data_off = meta_end;
    let data_end = data_off + p.data_len as usize;
    if data_end > bytes.len() {
        return Err("truncated archive".into());
    }
    let meta: serde_json::Value =
        serde_json::from_slice(&bytes[meta_off..meta_end]).map_err(|e| e.to_string())?;
    let expected = meta["data_sha256"]
        .as_str()
        .ok_or("no checksum in metadata")?;
    let actual = hex::encode(Sha256::digest(&bytes[data_off..data_end]));
    if expected == actual {
        Ok(())
    } else {
        Err("checksum mismatch".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hilbert_ids_follow_the_spec_layout() {
        assert_eq!(tile_id(0, 0, 0), 0);
        let mut ids: Vec<u64> = (0..2)
            .flat_map(|x| (0..2).map(move |y| tile_id(1, x, y)))
            .collect();
        ids.sort();
        assert_eq!(
            ids,
            vec![1, 2, 3, 4],
            "zoom 1 starts after the single zoom 0 tile"
        );
    }

    #[test]
    fn archive_round_trips_header_and_checksum() {
        let tiles = vec![
            Tile {
                z: 0,
                x: 0,
                y: 0,
                data: b"root".to_vec(),
            },
            Tile {
                z: 1,
                x: 1,
                y: 0,
                data: b"tile-one".to_vec(),
            },
        ];
        let meta = PackageMeta {
            package_id: "pkg-1".into(),
            expires_at_unix: 1_900_000_000,
        };
        let bytes = build(&tiles, &meta, (76.0, 25.0, 77.0, 26.0));
        let p = parse_header(&bytes).unwrap();
        assert_eq!(p.version, 3);
        assert_eq!(p.tile_entries, 2);
        assert_eq!(p.data_len, 4 + 8);
        verify_checksum(&bytes).unwrap();
    }

    #[test]
    fn tampered_tile_data_fails_the_checksum() {
        let tiles = vec![Tile {
            z: 0,
            x: 0,
            y: 0,
            data: b"root".to_vec(),
        }];
        let meta = PackageMeta {
            package_id: "pkg-2".into(),
            expires_at_unix: 1,
        };
        let mut bytes = build(&tiles, &meta, (0.0, 0.0, 1.0, 1.0));
        let last = bytes.len() - 1;
        bytes[last] ^= 0xFF;
        assert!(verify_checksum(&bytes).is_err());
    }

    #[test]
    fn metadata_carries_expiry() {
        let tiles = vec![Tile {
            z: 0,
            x: 0,
            y: 0,
            data: vec![1, 2, 3],
        }];
        let meta = PackageMeta {
            package_id: "pkg-3".into(),
            expires_at_unix: 42,
        };
        let bytes = build(&tiles, &meta, (0.0, 0.0, 1.0, 1.0));
        let p = parse_header(&bytes).unwrap();
        let start = HEADER_LEN + p.root_len as usize;
        let json: serde_json::Value =
            serde_json::from_slice(&bytes[start..start + p.meta_len as usize]).unwrap();
        assert_eq!(json["expires_at_unix"], 42);
        assert_eq!(json["package_id"], "pkg-3");
    }
}
