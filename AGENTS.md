# AGENTS.md — Sovereign GenEmu Engineering Constitution

This repository follows the **Sovereign Studio 6-Phase Spec-Driven Workflow** with strict 3-role separation (Product Director / Architect / Builder & Hostile Auditor).

## Non-Negotiable Rules
1. **One Work Order Per Branch/PR**: Execute `work_orders/WO-001.md` through `WO-012.md` sequentially. Never bundle multiple Work Orders into one PR.
2. **Zero `unsafe` in `genemu-core`**: `crates/genemu-core` MUST carry `#![forbid(unsafe_code)]` and zero external crate dependencies.
3. **Zero Copyrighted Assets**: NEVER commit Sega BIOS dumps, commercial ROMs (`*.bin`, `*.gen`, `*.smd`, `*.md` ROMs), or third-party copyleft/proprietary emulator code.
4. **Compile & Test Gate Before Handoff**: Every PR MUST pass:
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace`
   - `python3 scripts/run_hostile_audit.py`
5. **Android 15+ Compliance (`WO-010`)**:
   - Every `.so` MUST pass `scripts/verify_android_16kb.sh` (`LOAD` alignment `0x4000` / 16 KB).
   - Zero `INTERNET` permission; zero `READ_EXTERNAL_STORAGE`; SAF-only ROM loading; `android:allowBackup="false"`.
6. **Atomic State & Storage**: Corrupt save states (`SGEN`) MUST be rejected before mutating live emulator state. Battery SRAM (`.srm`) writes MUST use temp-file + fsync + atomic rename.
7. **Evidence-Backed Sign-Off**: Never claim a gate passed without pasting exact command output, test counts, ELF alignment output, or device logcat/screenshot evidence.
