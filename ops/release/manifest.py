#!/usr/bin/env python3
"""Generate a bounded release manifest for deployable repository artifacts."""

import hashlib
import json
import os
import sys
from datetime import datetime, timezone
from pathlib import Path


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> int:
    if len(sys.argv) < 3:
        print("usage: manifest.py OUTPUT ARTIFACT [ARTIFACT ...]", file=sys.stderr)
        return 2

    output = Path(sys.argv[1])
    artifacts = []
    for raw in sys.argv[2:]:
        path = Path(raw)
        if not path.is_file():
            print(f"artifact not found: {path}", file=sys.stderr)
            return 3
        artifacts.append({
            "path": str(path),
            "sha256": sha256(path),
            "bytes": path.stat().st_size,
        })

    manifest = {
        "schema": "nirapad-release-manifest/v1",
        "created_at": datetime.now(timezone.utc).isoformat().replace("+00:00", "Z"),
        "git_commit": os.environ.get("GITHUB_SHA") or os.environ.get("RELEASE_COMMIT", "unknown"),
        "git_ref": os.environ.get("GITHUB_REF") or os.environ.get("RELEASE_REF", "unknown"),
        "image": os.environ.get("RELEASE_IMAGE", "nirapad-local"),
        "artifacts": artifacts,
    }
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
