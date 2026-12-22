//! Off-host anchor file (spec 11.2): one signed checkpoint per line. The directory is an off-host
//! location chosen by the operator (for example a write-once bucket mount). Only signed
//! checkpoints are written here; the key never leaves the secret store.

use std::io::Write;
use std::path::Path;

use nirapad_audit_core::checkpoint::Checkpoint;
use serde_json::json;

pub const ANCHOR_FILE: &str = "anchors.jsonl";

/// Reads every anchor. A missing file is an empty list, the first run.
pub fn read(path: &Path) -> Result<Vec<Checkpoint>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("anchor file cannot be read".to_string()),
    };
    let mut out = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value =
            serde_json::from_str(line).map_err(|_| "anchor file is malformed".to_string())?;
        let last_id = v
            .get("last_id")
            .and_then(|x| x.as_u64())
            .ok_or_else(|| "anchor file is malformed".to_string())?;
        let chain_head = v
            .get("chain_head")
            .and_then(|x| x.as_str())
            .ok_or_else(|| "anchor file is malformed".to_string())?
            .to_string();
        let signature = v
            .get("signature")
            .and_then(|x| x.as_str())
            .and_then(|s| hex::decode(s).ok())
            .ok_or_else(|| "anchor file is malformed".to_string())?;
        out.push(Checkpoint {
            last_id,
            chain_head,
            signature,
        });
    }
    Ok(out)
}

/// Appends one anchor line.
pub fn append(path: &Path, cp: &Checkpoint) -> Result<(), String> {
    let line = json!({
        "last_id": cp.last_id,
        "chain_head": cp.chain_head,
        "signature": hex::encode(&cp.signature),
    });
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|_| "anchor file cannot be opened".to_string())?;
    writeln!(file, "{line}").map_err(|_| "anchor file cannot be written".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirapad_audit_core::checkpoint::sign_checkpoint;

    fn temp_file(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nirapad-anchor-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join(ANCHOR_FILE)
    }

    #[test]
    fn missing_file_is_an_empty_list() {
        let path = temp_file("missing");
        let _ = std::fs::remove_file(&path);
        assert!(read(&path).unwrap().is_empty());
    }

    #[test]
    fn appended_anchors_read_back_exactly() {
        let path = temp_file("roundtrip");
        let _ = std::fs::remove_file(&path);
        let a = sign_checkpoint(10, "aa", b"key");
        let b = sign_checkpoint(20, "bb", b"key");
        append(&path, &a).unwrap();
        append(&path, &b).unwrap();
        let back = read(&path).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].last_id, 20);
        assert_eq!(back[1].chain_head, "bb");
        assert_eq!(back[1].signature, b.signature);
    }

    #[test]
    fn malformed_file_is_refused() {
        let path = temp_file("malformed");
        std::fs::write(&path, "{\"last_id\":1}\n").unwrap();
        assert!(read(&path).is_err());
    }
}
