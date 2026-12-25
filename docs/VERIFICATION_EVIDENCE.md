# Sovereign GenEmu — Verification Evidence Ledger (`G1..G7`, `WO-001..WO-013`)

This document records command-verified evidence and explicit scope boundaries across all 7 verification gates defined in `manifests/verification_matrix.json` and all 13 sequential Work Orders (`WO-001..WO-013`).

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
| `WO-012` | `5b9df4f` | `a76d6fd` | Master assets wired, 12,500-case fuzz corpus, Phase 5 hostile audit & remediations |
| `WO-013` | *(this branch)* | *(pending merge)* | `sensorLandscape` lock, sticky immersive fullscreen & authentic Sega 6/3-button bezel overlay |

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

### `G6_ANDROID_16KB_AND_DEVICE` — Android 15+ 16 KB ELF & Physical Moto G (2025) Gate (**PASS**)
- **Native JNI Libraries (`frontends/android-jni`, NDK r27 `27.2.12479018`, `-Wl,-z,max-page-size=16384`)**:
  - `arm64-v8a/libgenemu_android_jni.so` and `x86_64/libgenemu_android_jni.so` — all 4 `LOAD` segments aligned `0x4000` (16 KB), FFI panics guarded with `catch_unwind`.
- **Gradle & APK Packaging**:
  - `.\gradlew.bat testDebugUnitTest assembleDebug assembleRelease --no-daemon`: `BUILD SUCCESSFUL`, **13/13 JUnit unit tests passed** (`GenEmuAndroidUnitTest` 4 + `SegaLayoutTest` 9, after `WO-013`), `:app:lintVitalRelease` passed.
  - `scripts/verify_android_16kb.sh` passed on `jniLibs`, extracted `app-debug.apk`, and extracted `app-release-unsigned.apk`, including both `libgenemu_android_jni.so` and `libandroidx.graphics.path.so` across `arm64-v8a` and `x86_64`.
  - `zipalign -c -P 16 4` exited `0` on both debug and release APKs (`useLegacyPackaging = false`).
- **Offline Security (`AndroidManifest.xml`, `AtomicStorage.kt`, `MainActivity.kt`)**:
  - `android:allowBackup="false"`, zero `INTERNET`, zero `READ_EXTERNAL_STORAGE`/`WRITE_EXTERNAL_STORAGE`, SAF-only bounded ROM loading (10 MB cap), `Files.move(..., REPLACE_EXISTING, ATOMIC_MOVE)` atomic writes without pre-deleting targets, strict CRC hex filename validation, `private external fun` JNI bindings.
- **Physical Motorola Moto G (2025) Verification (`ZT4222BMWN`)**:
  - Device: `moto g - 2025` (`kansas`), Android 16 (SDK 36), `arm64-v8a`, `720x1604 @ 280 dpi`.
  - `adb -s ZT4222BMWN install -r app-debug.apk`: `Success`; `nativeloader` loaded `base.apk!/lib/arm64-v8a/libgenemu_android_jni.so: ok`.
  - Live `GenEmuPerf` telemetry on physical hardware: steady **59.2–60.6 fps** (`59.9 fps` steady-state NTSC pacing) with bit-identical golden framebuffer CRC `0x87DBFE2D` at frame 120 (`size=320x224`) and zero fatal errors or crashes.
  - Visual screenshot verification on physical `ZT4222BMWN` confirmed centered 4:3 VDP output, visible top-right `Menu` button with ellipsized HUD pill, unclipped 6-button controls (`X Y Z` / `A B C`), `MODE`/`START`, `D-PAD`, and proper system-bar insets (in addition to landscape verification on Moto G 2025 API 35 AVD).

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

---

## `WO-013` — Landscape Lock, Immersive Fullscreen & Sega 6/3-Button Overlay Evidence

**Status: Build/packaging/tests/logic PASS; physical device verification completed on BLU B160V (`7040016025040287`) — physical Moto G (2025) `ZT4222BMWN` was not attached, so that device-specific exit check remains PENDING.**

### Implementation landed
- `AndroidManifest.xml`: `android:screenOrientation="sensorLandscape"` on `.MainActivity`; `android:allowBackup="false"`; zero `INTERNET` / `READ_EXTERNAL_STORAGE` / `WRITE_EXTERNAL_STORAGE` declarations (compiled APK permission dump lists only the AndroidX-generated `com.sovereign.genemu.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`).
- `MainActivity.kt`: `WindowCompat.setDecorFitsSystemWindows(window, false)`, `LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES` (API 28+), `WindowInsetsControllerCompat` hiding `Type.systemBars()` with `BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE` reapplied in `onCreate`/`onResume`/`onWindowFocusChanged(true)`, split `regionLabel`/`crc32Hex`/`statusMessage` state, persistent `six_button_mode` SharedPreferences, and `engine.setSixButtonPad(...)` applied after ROM load and on toggle.
- `SegaTouchOverlay.kt` (new): pure `SegaLayout` geometry + Compose 3-column `Left Bezel | Centered 4:3 Viewport | Right Bezel` overlay. Left bezel: compact 2-line ellipsized uppercase title + fps HUD, `MODE` pill (`48×24 dp`), Sega floating-disc D-pad drawn on Canvas (no `"D-PAD"` text) with 18% radial deadzone and 25°-half / 50°-wide diagonal sectors, adaptive `156 dp` disc diameter, `displayCutout` horizontal padding. Right bezel: top-right `MENU`/`CLOSE` button (`44×32 dp`), curved recessed `START` pill, 6-button parallel arc (`A/B/C` 54 dp, `X/Y/Z` 44 dp directly 55 dp above, 20° upward sweep), 3-button mode (60 dp `A/B/C`, `X/Y/Z` hidden), one shared multi-touch `pointerInput` hit region (slop 5 dp, chords/slide-over), press-scale/cyan glow + haptic tick, in-bezel Menu panel (Open ROM SAF, Save/Load State, CRT toggle, PAD 6↔3 toggle, Reset, region/CRC footer, status).

### Gates
- **Gradle** (`ANDROID_HOME`/`ANDROID_SDK_ROOT` = `%LOCALAPPDATA%\Android\Sdk`): `gradlew.bat testDebugUnitTest assembleDebug assembleRelease --no-daemon` -> exit `0`, `BUILD SUCCESSFUL`; `testDebugUnitTest` XML: `GenEmuAndroidUnitTest` 4 tests / 0 failures / 0 errors / 0 skipped + `SegaLayoutTest` 9 tests / 0 failures / 0 errors / 0 skipped (**13/13 passed**); `:app:lintVitalRelease` passed. APKs: `app-debug.apk` (9,801,774 bytes) and `app-release-unsigned.apk` (7,443,209 bytes).
- **16 KB ELF alignment**: `scripts/verify_android_16kb.sh` (Git Bash, `READELF` = NDK r27 `llvm-readelf.exe`) -> `PASS: All .so libraries are 16 KB ELF page-aligned.`, exit `0` (`arm64-v8a/libgenemu_android_jni.so`, `x86_64/libgenemu_android_jni.so`).
- **APK 16 KB zip alignment**: `zipalign -c -P 16 4` (build-tools 35.0.0) -> exit `0` on both `app-debug.apk` and `app-release-unsigned.apk`.
- **Manifest check**: `aapt2 dump xmltree app-debug.apk --file AndroidManifest.xml` -> `android:screenOrientation=6` (`sensorLandscape`), `android:allowBackup=false`.
- **Rust core gates**: `cargo fmt --all -- --check` -> exit `0`; `cargo clippy --workspace --all-targets -- -D warnings` -> exit `0`; `cargo test --workspace` -> exit `0` (**90 passed, 0 failed** across cli/core/unit/integration suites).
- **Hostile audit**: updated `scripts/run_hostile_audit.py` to require `WO-001..WO-013`, `SegaTouchOverlay.kt` (`SegaLayout` + `SegaTouchOverlay`), and `sensorLandscape`; `python scripts/run_hostile_audit.py` -> `HOSTILE AUDIT PASS: ... sensorLandscape lock ... WO-001..013 verified.`, exit `0`.

### Physical device verification (attached unit: BLU B160V, NOT Moto G)
- `adb devices`: only `7040016025040287` (`BLU B160V`, Android 14 / SDK 34, `720x1612 @ 280 dpi`; landscape `1612x720`, `ROTATION_90`). Physical Moto G (2025) `ZT4222BMWN` was not connected; AVD emulator binary/system images were absent from this host, so Moto G hardware/AVD rollout could not be re-run.
- `adb install -r app-debug.apk` -> `Success`; `am start -n com.sovereign.genemu/.MainActivity --ez demo true` launches; `adb logcat -d -s AndroidRuntime:E` was empty/zero fatal crashes across launches, menu toggles and held inputs.
- `GenEmuPerf` telemetry: steady **59.3–60.6 fps** after frame ramp (`fps=60.6 frames=180`, `60.0 fps=240`, `59.9 fps=300`), `size=320x224`, and bit-identical golden CRC `crc32=0x87DBFE2D` at frame 120.
- Immersive/fullscreen: `dumpsys window windows` for `com.sovereign.genemu/.MainActivity` reports `mAttrs={(0,0)(fillxfill) ... layoutInDisplayCutoutMode=shortEdges ...}` and `mBounds=Rect(0, 0 - 1612, 720)`, fullscreen `ROTATION_90`; `mAppBounds=Rect(70, 0 - 1612, 678)` reflects the 70 px (40 dp) physical left cutout; screenshots are full-bleed 1612x720 with no system bars.
- Pixel occupancy audit on screenshots (Python/Pillow/NumPy): 1612x720; 4:3 viewport columns `x=[326..1285]` (width 960, height 720, aspect `1.3333` exact). Left bezel `x=[0..325]`: content bbox `x=[80..315], y=[18..563]` → 10 px clearance to viewport (cutout-padded start at 80). Right bezel `x=[1286..1611]`: 6-button content bbox `x=[1310..1597], y=[18..570]` → 24 px clearance; 3-button bbox `x=[1298..1599], y=[18..534]` → 12 px clearance; open Menu bbox `x=[1300..1597], y=[18..675]` → 14 px clearance. Zero HUD/control pixels overlap the 4:3 viewport.
- Interaction evidence (screenshots in session temp ledger): Menu opens (`CLOSE` highlighted), `PAD: 6-BUTTON` toggle switches to `PAD: 3-BUTTON` (hides `X/Y/Z`, enlarges `A/B/C` to 60 dp along the same 20° arc), toggling again restores 6-button and persists; held-input captures confirm cyan press glow for `C`, `START`, `MODE`, and D-pad diagonal (`RIGHT+DOWN` both arms + SE diagonal ridge lit) with clean release back to neutral. Multi-finger chords (`A+B`, `B+C`) and slide-over (`A→X`, `A→C`, quarter-circle D-pad rolls) are covered by `SegaLayoutTest` (9/9 passing).
- **Cutout note (BLU B160V)**: its 40 dp notch leaves 146.3 dp inner left-bezel width after `displayCutout` padding, so the disc adaptively renders at ~138.3 dp to preserve cutout clearance and zero viewport overlap; on un-cutout-padded bezels `SegaLayout.dpadDiameterDp` returns the specified 156 dp. Physical Moto G (2025) punch-hole rendering and 148–160 dp measurement remain to be confirmed on `ZT4222BMWN`.
