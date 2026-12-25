#!/usr/bin/env python3
"""Automated Phase 5 Hostile Read-Only Audit for Sovereign GenEmu (`WO-012`)."""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FORBIDDEN_EXTS = {".bin", ".gen", ".smd", ".sg", ".srm", ".sav", ".sgen"}
SKIP_DIRS = {".git", "target", "node_modules", ".gradle", "build", "dist", ".kotlin"}


def should_skip(path: Path) -> bool:
    return any(part in SKIP_DIRS for part in path.relative_to(ROOT).parts)


def main() -> int:
    errors: list[str] = []

    # 1. Check for forbidden ROM/save binaries anywhere in workspace (outside build caches)
    for p in ROOT.rglob("*"):
        if should_skip(p):
            continue
        if p.is_file() and p.suffix.lower() in FORBIDDEN_EXTS:
            errors.append(f"Forbidden ROM/save artifact found: {p.relative_to(ROOT)}")

    # 2. Enforce #![forbid(unsafe_code)], zero unsafe tokens across src & tests, and zero deps in genemu-core
    core_dir = ROOT / "crates" / "genemu-core"
    core_lib = core_dir / "src" / "lib.rs"
    if not core_lib.exists() or "#![forbid(unsafe_code)]" not in core_lib.read_text(encoding="utf-8"):
        errors.append("crates/genemu-core/src/lib.rs is missing #![forbid(unsafe_code)]")

    for sub in ("src", "tests"):
        d = core_dir / sub
        if d.exists():
            for rs in d.rglob("*.rs"):
                text = rs.read_text(encoding="utf-8")
                if re.search(r"\bunsafe\s*(\{|fn\b|impl\b|trait\b)", text):
                    errors.append(f"Forbidden unsafe block in core/{sub}: {rs.relative_to(ROOT)}")

    core_cargo = core_dir / "Cargo.toml"
    if core_cargo.exists():
        cargo_text = core_cargo.read_text(encoding="utf-8")
        for m in re.finditer(
            r"\[((?:dev-|build-)?dependencies|target\.[^\]]+\.dependencies)\]([\s\S]*?)(\n\[|\Z)",
            cargo_text,
        ):
            dep_lines = [
                ln.strip()
                for ln in m.group(2).splitlines()
                if ln.strip() and not ln.strip().startswith("#")
            ]
            if dep_lines:
                errors.append(
                    f"crates/genemu-core [{m.group(1)}] must have zero external dependencies, found: {dep_lines}"
                )

    # 3. Validate all JSON manifests + verify every asset exists, is referenced by frontends, and 0 dead assets
    manifests_dir = ROOT / "manifests"
    for jf in sorted(manifests_dir.glob("*.json")):
        try:
            data = json.loads(jf.read_text(encoding="utf-8"))
            if data.get("schema_version") != 1:
                errors.append(f"Unexpected schema_version in {jf.name}")
        except Exception as exc:
            errors.append(f"Invalid JSON in {jf.name}: {exc}")

    frontend_sources_text = "\n".join(
        f.read_text(encoding="utf-8", errors="ignore")
        for f in (ROOT / "frontends").rglob("*")
        if not should_skip(f)
        and f.is_file()
        and f.suffix.lower() in {".rs", ".kt", ".kts", ".ts", ".js", ".html", ".xml"}
    )

    assets_manifest_path = manifests_dir / "assets_manifest.json"
    if assets_manifest_path.exists():
        am = json.loads(assets_manifest_path.read_text(encoding="utf-8"))
        declared_paths: set[Path] = set()
        for entry in am.get("assets", []):
            rel = Path(entry["path"])
            declared_paths.add(rel)
            full = ROOT / rel
            if not full.is_file() or full.stat().st_size == 0:
                errors.append(f"Missing or empty manifest asset: {rel}")
            rel_posix = rel.as_posix().removeprefix("assets/")
            if rel_posix not in frontend_sources_text:
                errors.append(f"Unwired dead asset (not referenced by any frontend): {rel}")

        assets_dir = ROOT / "assets"
        if assets_dir.exists():
            for f in assets_dir.rglob("*"):
                if f.is_file():
                    rel = f.relative_to(ROOT)
                    if rel not in declared_paths:
                        errors.append(f"Unreferenced dead asset outside assets_manifest.json: {rel}")

    # 4. Verify emulator_contract.json hardware constants match exact genemu-core declarations
    contract_path = manifests_dir / "emulator_contract.json"
    core_src = core_dir / "src"
    if contract_path.exists() and core_src.exists():
        contract = json.loads(contract_path.read_text(encoding="utf-8"))
        hw = contract.get("hardware", {})
        clock_text = (core_src / "clock.rs").read_text(encoding="utf-8")
        lib_text = core_lib.read_text(encoding="utf-8")
        ss_text = (core_src / "savestate.rs").read_text(encoding="utf-8")
        checks = [
            ("ntsc_master_clock_hz", 53693175, "NTSC_MCLK_HZ: u64 = 53_693_175;", clock_text),
            ("pal_master_clock_hz", 53203424, "PAL_MCLK_HZ: u64 = 53_203_424;", clock_text),
            ("m68k_divider", 7, "M68K_DIVIDER: u32 = 7;", clock_text),
            ("z80_divider", 15, "Z80_DIVIDER: u32 = 15;", clock_text),
            ("max_frame_width", 320, "MAX_FRAME_WIDTH: usize = 320;", lib_text),
            ("max_frame_height", 240, "MAX_FRAME_HEIGHT: usize = 240;", lib_text),
            ("default_audio_sample_rate_hz", 44100, "DEFAULT_SAMPLE_RATE_HZ: u32 = 44_100;", lib_text),
        ]
        for key, num, decl, src_text in checks:
            if hw.get(key) != num or decl not in src_text:
                errors.append(f"Contract mismatch for {key}: manifest={hw.get(key)}, expected `{decl}`")
        if contract.get("savestate", {}).get("magic") != "SGEN" or 'b"SGEN"' not in ss_text:
            errors.append("Savestate magic mismatch with savestate.rs")

    # 5. Enforce Android 15+ offline-first security & 16 KB packaging invariants
    android_manifest = ROOT / "frontends" / "android" / "app" / "src" / "main" / "AndroidManifest.xml"
    android_gradle = ROOT / "frontends" / "android" / "app" / "build.gradle.kts"
    if not android_manifest.exists():
        errors.append("Missing frontends/android/app/src/main/AndroidManifest.xml")
    else:
        am_text = android_manifest.read_text(encoding="utf-8")
        if 'android:screenOrientation="sensorLandscape"' not in am_text:
            errors.append('AndroidManifest.xml must lock MainActivity to android:screenOrientation="sensorLandscape"')
        if 'android:allowBackup="false"' not in am_text:
            errors.append('AndroidManifest.xml must declare android:allowBackup="false"')
        for forbidden_perm in (
            "android.permission.INTERNET",
            "android.permission.READ_EXTERNAL_STORAGE",
            "android.permission.WRITE_EXTERNAL_STORAGE",
        ):
            if forbidden_perm in am_text:
                errors.append(f"AndroidManifest.xml must not declare {forbidden_perm}")
    if not android_gradle.exists():
        errors.append("Missing frontends/android/app/build.gradle.kts")
    else:
        gr_text = android_gradle.read_text(encoding="utf-8")
        if "useLegacyPackaging = false" not in gr_text or '"arm64-v8a"' not in gr_text:
            errors.append("Android build.gradle.kts must set useLegacyPackaging = false and include arm64-v8a")

    # 6. Verify all 13 work orders, verification evidence, and no obsolete duplicate web worklet
    for i in range(1, 14):
        wo = ROOT / "work_orders" / f"WO-{i:03d}.md"
        if not wo.exists():
            errors.append(f"Missing work order file: {wo.relative_to(ROOT)}")

    sega_overlay = (
        ROOT / "frontends" / "android" / "app" / "src" / "main" / "java" / "com" / "sovereign" / "genemu" / "SegaTouchOverlay.kt"
    )
    if not sega_overlay.exists():
        errors.append("Missing frontends/android/app/src/main/java/com/sovereign/genemu/SegaTouchOverlay.kt")
    else:
        overlay_text = sega_overlay.read_text(encoding="utf-8")
        if "object SegaLayout" not in overlay_text:
            errors.append("SegaTouchOverlay.kt must define pure SegaLayout geometry")
        if "fun SegaTouchOverlay(" not in overlay_text:
            errors.append("SegaTouchOverlay.kt must define SegaTouchOverlay composable")
        if "OVERLAY: INWARD" not in overlay_text or "OVERLAY: BEZEL" not in overlay_text:
            errors.append("SegaTouchOverlay.kt must offer both inward and bezel overlay options")
    main_activity = (
        ROOT / "frontends" / "android" / "app" / "src" / "main" / "java" / "com" / "sovereign" / "genemu" / "MainActivity.kt"
    )
    if not main_activity.exists():
        errors.append("Missing frontends/android/app/src/main/java/com/sovereign/genemu/MainActivity.kt")
    elif "FLAG_KEEP_SCREEN_ON" not in main_activity.read_text(encoding="utf-8"):
        errors.append("MainActivity.kt must keep the screen awake during gameplay (FLAG_KEEP_SCREEN_ON)")

    if (ROOT / "frontends" / "web" / "audio-worklet.js").exists():
        errors.append("Obsolete duplicate frontends/web/audio-worklet.js must not exist")

    evidence_doc = ROOT / "docs" / "VERIFICATION_EVIDENCE.md"
    if not evidence_doc.exists():
        errors.append("Missing docs/VERIFICATION_EVIDENCE.md")

    if errors:
        print("HOSTILE AUDIT FAILED:")
        for e in errors:
            print(f"  - {e}")
        return 1

    print(
        "HOSTILE AUDIT PASS: Clean-room, zero-unsafe/zero-dep core, manifests, "
        "wired assets (0 dead), Android 15 security/16KB config, sensorLandscape lock, verification evidence, and WO-001..013 verified."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
