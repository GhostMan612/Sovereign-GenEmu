#!/usr/bin/env python3
"""Automated Phase 5 Hostile Read-Only Audit for Sovereign GenEmu."""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FORBIDDEN_EXTS = {".bin", ".gen", ".smd", ".sg", ".srm", ".sav", ".sgen"}


def main() -> int:
    errors: list[str] = []

    # 1. Check for forbidden ROM/save binaries in repo
    for p in ROOT.rglob("*"):
        if ".git" in p.parts or "target" in p.parts:
            continue
        if p.is_file() and p.suffix.lower() in FORBIDDEN_EXTS:
            errors.append(f"Forbidden ROM/save artifact found: {p.relative_to(ROOT)}")

    # 2. Enforce zero unsafe inside crates/genemu-core
    core_src = ROOT / "crates" / "genemu-core" / "src"
    if core_src.exists():
        for rs in core_src.rglob("*.rs"):
            text = rs.read_text(encoding="utf-8")
            if "unsafe " in text or "unsafe{" in text:
                errors.append(f"Forbidden unsafe block in core: {rs.relative_to(ROOT)}")

    # 3. Validate all JSON manifests
    manifests_dir = ROOT / "manifests"
    for jf in sorted(manifests_dir.glob("*.json")):
        try:
            data = json.loads(jf.read_text(encoding="utf-8"))
            if data.get("schema_version") != 1:
                errors.append(f"Unexpected schema_version in {jf.name}")
        except Exception as exc:
            errors.append(f"Invalid JSON in {jf.name}: {exc}")

    # 4. Verify all 12 work orders exist
    for i in range(1, 13):
        wo = ROOT / "work_orders" / f"WO-{i:03d}.md"
        if not wo.exists():
            errors.append(f"Missing work order file: {wo.relative_to(ROOT)}")

    if errors:
        print("HOSTILE AUDIT FAILED:")
        for e in errors:
            print(f"  - {e}")
        return 1

    print("HOSTILE AUDIT PASS: Clean-room, zero-unsafe core, manifests, and WO-001..012 verified.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
