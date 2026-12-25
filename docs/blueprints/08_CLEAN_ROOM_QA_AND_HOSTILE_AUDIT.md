# Blueprint 08 — Clean-Room Verification Matrix & Phase 5 Hostile Audit

## 1. Seven Mandatory Verification Gates (`G1..G7`)
1. **`G1` Rust Core & Lint**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
2. **`G2` M68000 SingleStepTests**: 100% pass across implemented opcode groups in `crates/genemu-core/tests/m68k_sst.rs`.
3. **`G3` Z80 `zexdoc`**: 100% pass on documented Z80 instructions.
4. **`G4` VDP Golden Framebuffer**: Open-source 240p Test Suite (MD) & homebrew VDP/DMA/Sprite test ROMs verified via `genemu-cli --headless 120`.
5. **`G5` Save-State & Cross-Target Determinism**: `step(60)->save->step(60).crc32 == load->step(60).crc32`, matching across x86_64, ARM64, and WASM.
6. **`G6` Android 16 KB ELF & Physical Device**: `scripts/verify_android_16kb.sh` + `./gradlew testDebugUnitTest assembleDebug` + Moto G (2025) `adb` install, screenshot, and zero-crash logcat.
7. **`G7` Web WASM + AudioWorklet**: `cargo check --target wasm32-unknown-unknown` + `npm run build` + 60 fps browser verification.

## 2. Phase 5 Hostile Read-Only Audit (`scripts/run_hostile_audit.py`)
Automated + manual read-only audit before `v1.0.0`:
- Zero `unsafe` in `crates/genemu-core`.
- Zero commercial ROM extensions tracked in git.
- All JSON manifests parse cleanly and match code constants.
- Every doc claim (`docs/blueprints/*`, `README.md`) reconciled against actual source files.
- Fuzz test ROM parser & `SGEN` loader against empty, truncated, oversized, and random-byte inputs (zero panics).
