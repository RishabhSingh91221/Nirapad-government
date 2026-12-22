#!/usr/bin/env python3
import json, sys
from pathlib import Path

def keys(path):
    return set(json.loads(path.read_text()).keys())

def main():
    root = Path(__file__).resolve().parents[2]
    pairs = [
        (root / "i18n" / "en.json", root / "i18n" / "hi.json"),
        (root / "web" / "control-centre" / "src" / "i18n" / "en.json",
         root / "web" / "control-centre" / "src" / "i18n" / "hi.json"),
    ]
    failed = False
    for en, hi in pairs:
        if not en.exists() or not hi.exists():
            print(f"missing {en} or {hi}"); failed = True; continue
        ke, kh = keys(en), keys(hi)
        if ke != kh:
            print(f"mismatch {en.parent}: only_en={ke-kh} only_hi={kh-ke}"); failed = True
        else:
            print(f"ok {en.parent} ({len(ke)} keys)")
    sys.exit(1 if failed else 0)

if __name__ == "__main__":
    main()
