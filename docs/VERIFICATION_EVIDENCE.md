# Sovereign GenEmu — Verification Evidence Ledger (`G1..G7`, `WO-001..WO-012`)

This document records command-verified evidence and explicit scope boundaries across all 7 verification gates defined in `manifests/verification_matrix.json` and all 12 sequential Work Orders (`WO-001..WO-012`).

---

## Sequential Work Order Merge Ledger (`main`)

| Work Order | Feature Commit | Merge Commit (`--no-ff`) | Scope |
|---|---|---|---|
| Phase 0 | `138bbd4` | `138bbd4` | Baseline repository, constitution, blueprints, manifests |
| `WO-001` | `482506a` | `2410a94` | Seed slice, ROM parser, bus skeleton, CLI, CI gate |
| `WO-002` | `b0626ff` | `b503d9a` | M68000 Part 1 (registers, 14 EA modes, static 65,536-entry decode table) |
| `WO-003` | `8591832` | `a5c8e1a` | M68000 Part 2 (BCD, MUL/DIV, exceptions, IRQs, TAS quirk, SST harness) |
| `WO-004` | `9af091a` | `79771d3` | YM7101 VDP Part 1 (24 regs, VRAM/CRAM/VSRAM, latch, 3 DMA modes) |
| `WO-005` | `2147b29` | `822aa55` | YM7101 VDP Part 2 (scanline renderer, MCLK scheduler, golden CRC `0x87DBFE2D`) |
| `WO-006` | `75a8fa4` | `1816ba8` | 3/6-button TH input state machine & Desktop SDL2 frontend |
| `WO-007` | `a2cee69` | `31342b3` | Zilog Z80 co-processor, 68k bus arbitration & SN76489 PSG |
| `WO-008` | `98c2981` | `8bc5ddf` | YM2612 6-ch FM synth, Ch6 DAC, Ch3 special, Timers A/B & stereo resampler |
| `WO-009` | `14066b3` | `86d8d9c` | Battery SRAM, SSF2 mapper, atomic `SGEN` v1 save states & `SGMV` replay |
| `WO-010` | `e671a21` | `3c22342` | Android Kotlin/Compose + 16 KB ELF JNI (`arm64-v8a` + `x86_64`) + Moto G AVD gate |
| `WO-011` | `9d12434` | `dcaf2a2` | WebAssembly `wasm-bindgen` + Vite/TS zero-copy Canvas + AudioWorklet + IndexedDB |
| `WO-012` | *(this PR)* | *(this PR)* | Master assets wired, 12,500-case fuzz corpus, Phase 5 hostile audit & remediations |

---

## Gate-by-Gate Evidence

### `G1_RUST_CORE` — Format, Clippy, Workspace Tests & Hostile Audit (**PASS**)
- **Commands**:
  - `cargo fmt --all -- --check` (plus `frontends/web-wasm` and `frontends/android-jni`) -> exit `0`
  - `cargo clippy --workspace --all-targets -- -D warnings` -> exit `0` (zero warnings)
  - `cargo test --workspace` -> exit `0`:
    - `genemu-cli` unit tests: **3 passed, 0 failed**
    - `genemu-core` unit tests: **45 passed, 0 failed**
    - `genemu-core` `tests/m68k_sst.rs`: **36 passed, 0 failed**
    - `genemu-core` `tests/z80_zexdoc.rs`: **5 passed, 0 failed**
    - `genemu-core` `tests/fuzz_parsers.rs`: **1 passed (12,500 malformed/corrupt/valid-CRC fuzz inputs), 0 failed**
    - Total workspace tests: **90 passed, 0 failed**
  - `python scripts/run_hostile_audit.py` -> exit `0` (`HOSTILE AUDIT PASS`)
- **Invariants verified**:
  - `crates/genemu-core/src/lib.rs` enforces `#![forbid(unsafe_code)]`; zero `unsafe` blocks across `src/` and `tests/`; zero dependencies in `crates/genemu-core/Cargo.toml`.
  - Zero copyrighted assets or forbidden ROM/save extensions anywhere in the repository.
  - All 5 assets declared in `manifests/assets_manifest.json` exist, are non-empty, are actively wired into frontends (Android `assets.srcDirs` + `GlesEmulatorView.kt` loads `shaders/crt_subtle.glsl`; Web `main.ts` imports `icons/genemu_icon.png`, `controls/dpad_8way.svg`, `controls/buttons_abcxyz.svg`, and `sfx/state_save.wav`), and zero unreferenced dead assets exist under `assets/`.

### `G2_M68K_SST` — Motorola 68000 SingleStepTests Harness (**PASS — Embedded Corpus; Full External Corpus Supported**)
- Verified via `crates/genemu-core/tests/m68k_sst.rs` (**36/36 tests passing**), covering all 14 EA modes, BCD (`ABCD`/`SBCD`/`NBCD`), `MULU`/`MULS`/`DIVU`/`DIVS` (including `i32::MIN / -1` overflow without panic and divide-by-zero vector 5), privilege violations, Trace vector 9, NMI level 7, Genesis `TAS` read-modify-write quirk, and 12 embedded SingleStepTests JSON vectors.
- **Scope note**: The external multi-gigabyte `SingleStepTests/m68000` JSON corpus is not committed to keep the repo clean-room and lightweight; setting `SST_M68K_DIR=<path>` runs `sst_external_directory_if_configured` directly against the external corpus.

### `G3_Z80_ZEXDOC` — Zilog Z80 Core Verification (**PASS — Clean-Room ZEXDOC-Class Suite**)
- Verified via `crates/genemu-core/tests/z80_zexdoc.rs` (**5/5 integration tests**) + `audio::z80::tests` (**2/2 unit tests**), covering 8-bit ALU/flags, exhaustive 20,000-case valid BCD `DAA` (addition and subtraction), `CB`/`ED`/`DD`/`FD`/`DDCB`/`FDCB` instruction groups, `EXX`/`EX (SP),HL`/`DJNZ`/`LDDR`/`CPDR`, `EI` delay, and `IM 1` VBlank interrupt vectoring.
- **Scope note**: Third-party `zexdoc.com` binary is not bundled in this clean-room repository; all documented Z80 instruction groups above are verified natively in Rust.

### `G4_VDP_GOLDEN_CRC` — YM7101 VDP Golden Framebuffer CRC32 (**PASS**)
- Command: `.\target\release\genemu-cli.exe --headless 120 --demo`
- Output: `Frames: 120 (320x224) | FB CRC32: 0x87DBFE2D | Audio i16 drained: 176626`
- Release throughput benchmark on x86_64 host: **1,223.9 ms for 120 frames (98.0 fps / 10.2 ms per frame)**.
- Identical golden CRC `0x87DBFE2D` independently verified on Desktop CLI, Desktop SDL2 (`frontends/desktop-sdl2` release `--demo --frames 15`, 2/2 desktop tests passing), Android 15 JNI (`GenEmuPerf` frame 120), and WebAssembly (`genemu-wasm` unit test).

### `G5_SAVESTATE_DETERMINISM` — Atomic `SGEN` v1 & `SGMV` Replay Determinism (**PASS**)
- Verified via `tests::g5_savestate_determinism_step60_save_step60_matches_load_step60_video_and_audio` (bit-identical video CRC32 AND audio CRC32 across `step(60) -> save -> step(60)` vs `load -> step(60)`), `cli_record_and_replay_reproduce_identical_video_and_audio_crc32`, 3,000 corrupted `SGEN` header/CRC fuzz inputs proving zero live-state mutation on rejection, and 2,000 valid-CRC crafted `SGEN` payloads verifying strict field bounds in `EmulatorSnapshot::decode()`.

### `G6_ANDROID_16KB_AND_DEVICE` — Android 15+ 16 KB ELF & Moto G (2025) Runtime Gate (**16 KB ELF / APK / JUnit / AVD PASS; Physical USB Device Pending Hardware Attachment**)
- **Native JNI Libraries (`frontends/android-jni`, NDK r27 `27.2.12479018`, `-Wl,-z,max-page-size=16384`)**:
  - `arm64-v8a/libgenemu_android_jni.so` and `x86_64/libgenemu_android_jni.so` — all 4 `LOAD` segments aligned `0x4000` (16 KB), FFI panics guarded with `catch_unwind`.
- **Gradle & APK Packaging**:
  - `.\gradlew.bat testDebugUnitTest assembleDebug assembleRelease --no-daemon`: `BUILD SUCCESSFUL`, **4/4 JUnit unit tests passed** (`GenEmuAndroidUnitTest`), `:app:lintVitalRelease` passed.
  - `scripts/verify_android_16kb.sh` passed on `jniLibs`, extracted `app-debug.apk`, and extracted `app-release-unsigned.apk`, including both `libgenemu_android_jni.so` and `libandroidx.graphics.path.so` across `arm64-v8a` and `x86_64`.
  - `zipalign -c -P 16 4` exited `0` on both debug and release APKs (`useLegacyPackaging = false`).
- **Offline Security (`AndroidManifest.xml`, `AtomicStorage.kt`, `MainActivity.kt`)**:
  - `android:allowBackup="false"`, zero `INTERNET`, zero `READ_EXTERNAL_STORAGE`/`WRITE_EXTERNAL_STORAGE`, SAF-only bounded ROM loading (10 MB cap), `Files.move(..., REPLACE_EXISTING, ATOMIC_MOVE)` atomic writes without pre-deleting targets, strict CRC hex filename validation, `private external fun` JNI bindings.
- **Moto G (2025) Runtime Verification**:
  - **Environment note**: No physical USB Moto G (2025) device was attached to the workstation during automated execution (`adb devices` empty). Live runtime verification ran on the local **Moto G (2025) API 35 AVD** (`Profile_moto_g_-_2025_API35`, `720x1604`, `280 dpi`, Android 15 SDK 35, `x86_64`, WHPX + Intel UHD Graphics 620 host GPU); `arm64-v8a` `.so` is packaged and 16 KB ELF-verified in both debug and release APKs ready for physical USB Moto G (2025) testing.
  - **AVD runtime results**: Streamed install `Success`; launched `--ez demo true`, rotated to landscape (`wm user-rotation lock 1`), backgrounded and resumed with zero crashes/fatals; `GenEmuPerf` confirmed bit-identical golden framebuffer CRC `0x87DBFE2D` at frame 120 (`23.9–34.3 fps` inside WHPX VM vs `98.0 fps` native x86_64; physical ARM64 60 fps check pending USB hardware attachment). Visual inspection confirmed centered 4:3 VDP output, unclipped 6-button controls (`X Y Z` / `A B C`), `MODE`/`START`, `D-PAD`, and proper system-bar insets.

### `G7_WEB_WASM_AUDIOWORKLET` — WebAssembly + Vite/TypeScript Browser Gate (**Build & Unit PASS; Interactive Browser 60 fps Pending Browser Launch**)
- `cargo check --manifest-path frontends/web-wasm/Cargo.toml --target wasm32-unknown-unknown` -> exit `0`.
- `cargo test --manifest-path frontends/web-wasm/Cargo.toml` -> **1 passed, 0 failed** (verifies `0x87DBFE2D` golden CRC at frame 120, `320x224` RGBA buffer, audio drain, and `SGEN` save/load round-trip).
- `wasm-pack build frontends/web-wasm --target web --release --out-dir ../web/src/pkg` -> exit `0` (`wasm-opt` optimized, `145.81 kB` raw / `55.85 kB` gzip).
- `npm run build` (`tsc --noEmit && vite build`) in `frontends/web` -> exit `0`, bundling zero-copy linear-memory `<canvas>` with memory-growth view refresh, PAL/NTSC pacing, `AudioWorklet` silent-underrun stereo ring buffer, Web Gamepad API, `visibilitychange`/`blur` cleanup, `IndexedDB` persistence, and all wired clean-room icons/SVGs/save chime.
- **Scope note**: Production WASM + Vite bundle compiles cleanly with zero TypeScript errors; interactive live browser 60 fps profiling is pending manual `npm run preview` launch in a browser.

---

## Phase 5 Hostile Read-Only Audit Remediations (`WO-012`)
An independent read-only hostile audit identified 2 `CRITICAL`, 7 `HIGH`, and 9 `MEDIUM` findings — all remediated in `WO-012`:
1. **`[CRITICAL]` `bus.rs` 24-bit SRAM wrap underflow**: Masked `sram_start`/`sram_end` to 24 bits before range comparison + added explicit regression test in `fuzz_parsers.rs`.
2. **`[CRITICAL]` `savestate.rs` unchecked `EmulatorSnapshot::decode()` bounds & header reserved bytes**: Enforced strict validation on reserved bytes `9..12`, `mclk_hz > 0`, `sample_rate`, `phase_num < mclk_hz`, finite DC-blocker floats, `psg.latched_chan < 4`, `vdp.code/current_line`, and all `ym2612` operator/channel/LFO ranges + added 2,000 valid-CRC crafted `SGEN` fuzz cases.
3. **`[HIGH]` Asset wiring & dead files**: Removed obsolete duplicate `frontends/web/audio-worklet.js`, bundled `assets/` into Android APK (`assets.srcDirs`) loading `shaders/crt_subtle.glsl` live in `GlesEmulatorView.kt`, and wired `genemu_icon.png`, `dpad_8way.svg`, `buttons_abcxyz.svg`, and `state_save.wav` into `frontends/web`.
4. **`[HIGH]` Android security hardening**: Replaced delete-before-rename with `Files.move(..., REPLACE_EXISTING, ATOMIC_MOVE)` in `AtomicStorage.kt`; capped SAF ROM reads at 10 MB in `MainActivity.kt`; sanitized `|` in JNI/WASM ROM titles and enforced strict hex regex for `.srm`/`.sgen` filenames; changed `NativeEmulator` JNI externals to `private` and wrapped Rust FFI boundaries in `catch_unwind`.
5. **`[HIGH]` Multi-target CI & Audit Script**: Expanded `.github/workflows/ci.yml` to cover Rust core + golden CRC + WASM + Vite web bundle + Android 16 KB ELF + Gradle unit/debug APK; hardened `scripts/run_hostile_audit.py` to scan `tests/`, all Cargo dependency tables, asset reference coverage, exact core constants, and Android 16 KB packaging config.
6. **`[MEDIUM]` Frontend polish & doc accuracy**: Added PAL/NTSC pacing to Android and Web, `accumMs` clamping and `blur` key-clear in Web, `SOURCE_JOYSTICK`/`SOURCE_GAMEPAD` filtering + HUD status + in-game Open ROM button in Android, `CPDR` coverage in `z80_zexdoc.rs`, unified `1.0.0` versions, and exact `SST_M68K_DIR` + gate scope transparency.
