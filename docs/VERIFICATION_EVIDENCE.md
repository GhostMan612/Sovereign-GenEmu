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
| `WO-013` | `bc85e75` | `e3b69ac` | `sensorLandscape` lock, sticky immersive fullscreen & authentic Sega 6/3-button bezel overlay |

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

**Status: Build/packaging/tests/logic PASS; physical device verification completed on BLU B160V (`7040016025040287`). Physical Moto G (2025) `ZT4222BMWN` was not attached during the WO-013 run itself; it was later reconnected and verified on the follow-up build below.**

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
- `adb devices`: only `7040016025040287` (`BLU B160V`, Android 14 / SDK 34, `720x1612 @ 280 dpi`; landscape `1612x720`, `ROTATION_90`). Physical Moto G (2025) `ZT4222BMWN` was not connected during WO-013; AVD emulator binary/system images were absent from this host, so Moto G hardware/AVD rollout was deferred (hardware later verified on the follow-up build below).
- `adb install -r app-debug.apk` -> `Success`; `am start -n com.sovereign.genemu/.MainActivity --ez demo true` launches; `adb logcat -d -s AndroidRuntime:E` was empty/zero fatal crashes across launches, menu toggles and held inputs.
- `GenEmuPerf` telemetry: steady **59.3–60.6 fps** after frame ramp (`fps=60.6 frames=180`, `60.0 fps=240`, `59.9 fps=300`), `size=320x224`, and bit-identical golden CRC `crc32=0x87DBFE2D` at frame 120.
- Immersive/fullscreen: `dumpsys window windows` for `com.sovereign.genemu/.MainActivity` reports `mAttrs={(0,0)(fillxfill) ... layoutInDisplayCutoutMode=shortEdges ...}` and `mBounds=Rect(0, 0 - 1612, 720)`, fullscreen `ROTATION_90`; `mAppBounds=Rect(70, 0 - 1612, 678)` reflects the 70 px (40 dp) physical left cutout; screenshots are full-bleed 1612x720 with no system bars.
- Pixel occupancy audit on screenshots (Python/Pillow/NumPy): 1612x720; 4:3 viewport columns `x=[326..1285]` (width 960, height 720, aspect `1.3333` exact). Left bezel `x=[0..325]`: content bbox `x=[80..315], y=[18..563]` → 10 px clearance to viewport (cutout-padded start at 80). Right bezel `x=[1286..1611]`: 6-button content bbox `x=[1310..1597], y=[18..570]` → 24 px clearance; 3-button bbox `x=[1298..1599], y=[18..534]` → 12 px clearance; open Menu bbox `x=[1300..1597], y=[18..675]` → 14 px clearance. Zero HUD/control pixels overlap the 4:3 viewport.
- Interaction evidence (screenshots in session temp ledger): Menu opens (`CLOSE` highlighted), `PAD: 6-BUTTON` toggle switches to `PAD: 3-BUTTON` (hides `X/Y/Z`, enlarges `A/B/C` to 60 dp along the same 20° arc), toggling again restores 6-button and persists; held-input captures confirm cyan press glow for `C`, `START`, `MODE`, and D-pad diagonal (`RIGHT+DOWN` both arms + SE diagonal ridge lit) with clean release back to neutral. Multi-finger chords (`A+B`, `B+C`) and slide-over (`A→X`, `A→C`, quarter-circle D-pad rolls) are covered by `SegaLayoutTest` (9/9 passing).
- **Cutout note (BLU B160V)**: its 40 dp notch leaves 146.3 dp inner left-bezel width after `displayCutout` padding, so the disc adaptively renders at ~138.3 dp to preserve cutout clearance and zero viewport overlap; on un-cutout-padded bezels `SegaLayout.dpadDiameterDp` returns the specified 156 dp. Moto G (2025) punch-hole cutout rendering and physical-layout measurement were subsequently completed on `ZT4222BMWN` (follow-up section below).

---

## Follow-up (user-directed): Screen Wakelock, 62% Thumb Zone & Dual Overlay Options (`fix/android-recenter-touch-controls`)

**Scope note:** Per user request this follow-up supersedes the single WO-013 zero-overlap default. It restores the original ~62% vertical thumb placement, keeps the display awake while the emulator is in the foreground, and makes the overlay placement selectable: `OVERLAY: INWARD` (default; controls shift 48 dp inward toward screen center and float above the viewport side edges) and `OVERLAY: BEZEL` (classic WO-013 cutout-safe, zero-viewport-overlap placement). The choice is persisted in `genemu_ui/inward_overlay` (default `true`).

### Implementation
- `MainActivity.kt`: `window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)` in `onCreate`; `inwardOverlay` loaded from `SharedPreferences` (`KEY_INWARD_OVERLAY = "inward_overlay"`, default `true`) and persisted by `updateInwardOverlay`; passed to `SegaTouchOverlay` with `onToggleInwardOverlay`.
- `SegaTouchOverlay.kt`: restored `THUMB_CENTER_FRACTION = 0.62f`; added `CONTROL_INWARD_SHIFT_DP = 48f`; pure `SegaLayout` helpers `leftControlCenterXDp`, `rightControlCenterXDp`, `bezelDpadCenterXDp`, `bezelFaceCenterXDp`, `faceClusterScale`; full-window touch-controls layer drawn after the viewport so inward controls remain visible and hit-testable over viewport edges; cutout-safe clamping; hoisted `menuOpen` hides `START`/face cluster while the Menu panel is open; Menu action toggles `OVERLAY: INWARD` <-> `OVERLAY: BEZEL` (panel spacing trimmed so all actions fit). Inward mode keeps full 156 dp D-pad / 159.25 dp 6-button cluster; bezel mode scales each cluster to fit its cutout-safe bezel and keeps zero viewport overlap.
- `SegaLayoutTest.kt`: 11 tests (previously 9), adding exact 62% vertical + inward-shift coverage and cutout-safe classic-bezel coverage.
- `scripts/run_hostile_audit.py`: now requires `FLAG_KEEP_SCREEN_ON` in `MainActivity.kt` and both `OVERLAY: INWARD` / `OVERLAY: BEZEL` options in `SegaTouchOverlay.kt`.

### Gates
- **Gradle**: `.\gradlew.bat testDebugUnitTest assembleDebug assembleRelease --no-daemon` -> exit `0`, `BUILD SUCCESSFUL in 1m 41s`; XML results `GenEmuAndroidUnitTest` 4 tests / 0 failures / 0 errors + `SegaLayoutTest` 11 tests / 0 failures / 0 errors (**15/15 passed**). APKs: `app-debug.apk` 9,806,252 bytes; `app-release-unsigned.apk` 7,443,209 bytes.
- **16 KB ELF alignment**: `scripts/verify_android_16kb.sh` (Git Bash, NDK r27 `llvm-readelf.exe`) -> `PASS: All .so libraries are 16 KB ELF page-aligned.`, exit `0`.
- **APK packaging/security**: `zipalign -c -P 16 4` exit `0` on both debug and release APKs; `aapt2 dump permissions app-debug.apk` lists only AndroidX-generated `com.sovereign.genemu.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION` (zero `INTERNET` / storage); manifest `screenOrientation=6` (`sensorLandscape`), `allowBackup=false`.
- **Rust core gates**: `cargo fmt --all -- --check` exit `0`; `cargo clippy --workspace --all-targets -- -D warnings` exit `0`; `cargo test --workspace` exit `0` (**90 passed, 0 failed**: 3 cli + 45 core unit + 1 fuzz + 36 SST + 5 Z80).
- **Hostile audit**: `python scripts/run_hostile_audit.py` -> `HOSTILE AUDIT PASS: ... sensorLandscape lock, verification evidence, and WO-001..013 verified.`, exit `0`.

### Physical device verification (follow-up build on Moto G (2025) `ZT4222BMWN` and BLU B160V `7040016025040287`)

#### Moto G (2025) (`ZT4222BMWN`, Android 16 / SDK 36, `kansas`, `arm64-v8a`)
- Device: `moto g - 2025`, physical `720x1604 @ 280 dpi`, landscape `1604x720`. `displayCutout` is a 60x70 px top-center notch in portrait (`cutoutSpec={M -30,0 L 30,0 L 30,70 L -30,70 Z}`) that rotates to a 70x60 px side cutout (`40 dp x 34.3 dp`): `Rect(0,330-70,390)` under `ROTATION_90` and `Rect(1534,330-1604,390)` under `ROTATION_270`. `sensorLandscape` allowed both rotations during testing, exercising cutout-safe layout with the notch on both left and right edges.
- `adb -s ZT4222BMWN install -r app-debug.apk` -> `Success`; `pm clear com.sovereign.genemu` -> clean default; `am start -n com.sovereign.genemu/.MainActivity --ez demo true`; `logcat -d -s AndroidRuntime:E` empty across launches, Menu toggles, both overlay/pad modes, held inputs, force-stop/relaunch, and wakelock test; `mCurrentFocus=Window{... com.sovereign.genemu/com.sovereign.genemu.MainActivity}`.
- **Viewport**: measured saturated game surface `x=[322..1281]`, width `960 px` = exact 4:3 in `1604x720`; full-bleed 1604x720 screenshots with no system bars; `mBounds=Rect(0, 0 - 1604, 720)`.
- **Inward mode (default, 6-button)**: D-pad grey bbox `x=[111..379] y=[312..580]`, width `269 px`, center `(245,446)`; floats `58 px` over left viewport edge. Face cluster `x=[1220..1498] y=[322..570]`, width `279 px`, center `(1359,446)`; floats `62 px` over right viewport edge. `MODE` cx `244.5`, `START` cx `1358.5`. Cutout clearance: when notch is on the right (`ROTATION_270`), face cluster right edge `1498 px` vs notch start `1534 px` (`35 px` clear); when notch is on the left (`ROTATION_90`), D-pad left edge `111 px` vs notch end `70 px` (`40 px` clear). HUD `x=[14..310]` with notch on right / `x=[84..310]` with notch on left; `MENU` `x=[1443..1519] y=[18..73]` (right-notch rotation) / clickable `[1510,4][1594,88]` (left-notch rotation).
- **Classic bezel mode, 6-button**: under `ROTATION_270` (notch right) D-pad `x=[27..295] y=[312..580]` width `269 px`, center `(161,446)`, `26 px` clearance to viewport; face cluster `x=[1286..1530] y=[337..555]` width `245 px` (=140 dp, scaled to fit the cutout-safe 144 dp right bezel), center `(1408,446)`, `4 px` to viewport and `3 px` to notch (`zero` overlap). Under `ROTATION_90` (notch left; also the persisted layout after force-stop/relaunch) D-pad `x=[79..312] y=[329..562]` width `234 px` (=136 dp fit disc after cutout padding), center `(195.5,445.5)`, `9 px` from notch and `9 px` from viewport; face cluster `x=[1304..1582] y=[322..571]` width `279 px`, center `(1443,446.5)`, `22 px` to viewport and `21 px` right margin; zero viewport overlap.
- **3-button toggle**: inward face cluster `x=[1208..1509] y=[358..533]` width `302 px`, center `(1358.5,445.5)`, floats `74 px` over right viewport edge; classic bezel face cluster `x=[1292..1593] y=[358..534]` width `302 px`, center `(1442.5,446)`, `10 px` gap to viewport and `10 px` right margin, zero overlap; D-pad respectively inward `[111..379]` and classic `[79..312]`. Restoring 6-button/inward returned exact baseline bounds `[111..379]` / `[1220..1498]`.
- **Menu panel fit + persistence**: open Menu panel pixel bbox `x=[1296..1519] y=[84..685]` under right-notch rotation (`84 px` right screen margin, `14 px` clear of the right-edge notch, `34 px` bottom margin); under left-notch rotation `x=[1296..1589] y=[84..685]` (`14 px` right margin, `34 px` bottom margin). UI hierarchy confirms labels `PAD: 6-BUTTON`/`PAD: 3-BUTTON`, `OVERLAY: INWARD`/`OVERLAY: BEZEL`, clickable action rows under left-notch rotation `[1310,442][1576,496]` (PAD) and `[1310,496][1576,550]` (OVERLAY), with all actions including `RESET (SOFT)` visible. SharedPreferences (`run-as com.sovereign.genemu cat shared_prefs/genemu_ui.xml`): toggling to bezel wrote `<boolean name="inward_overlay" value="false" />`; after `am force-stop` + relaunch it remained `false` with classic layout persisted; toggling 3-button wrote `inward_overlay=true`/`six_button_mode=false`; restoring wrote both `true`.
- **Touch over viewport / hit-testing**: holding `(350,446)` (D-pad right arm inside viewport overlap region) in inward mode lit the right arm cyan/blue; holding `(1267,538)` (A button overlapping viewport edge) lit `A` blue; in classic mode holding `(280,446)` lit the right arm and `(1351,538)` lit `A`. Negative control: in classic mode touching `(350,446)` inside the viewport produced no control press. Release returned controls to neutral; `AndroidRuntime:E` empty.
- **Wakelock / 60 fps**: window flags `fl=KEEP_SCREEN_ON ...`; `screen_off_timeout=30000` ms; after `36.0 s` idle (`13:15:57.042` -> `13:16:33.047`) `mWakefulness=Awake`, `mHoldingDisplaySuspendBlocker=true`, `isKeyguardShowing=false`, `mShowingDream=false`, `mDreamingLockscreen=false`, focus remained `com.sovereign.genemu/.MainActivity`; `GenEmuPerf` advanced `frames=10740` -> `frames=12840` at sustained `59.9 fps`; capture non-black (`mean=94.4`, `65.6%` non-black pixels). Clean relaunch telemetry: frame 60 `60.3 fps`, frame 120 `60.2 fps` with bit-identical golden `crc32=0x87DBFE2D`, `size=320x224`; steady `59.8-60.2 fps` through frame 360; `AndroidRuntime:E` empty.

#### BLU B160V (`7040016025040287`, Android 14 / SDK 34)
- Device: BLU B160V, Android 14 / SDK 34, `720x1612 @ 280 dpi`, landscape `1612x720`, `ROTATION_90`, physical left cutout `70 px` (`40 dp`). `adb install -r app-debug.apk` -> `Success`; `pm clear com.sovereign.genemu` clean default; `am start -n com.sovereign.genemu/.MainActivity --ez demo true`; `logcat -d -s AndroidRuntime:E` empty across all mode/menu/touch/wakelock tests. `mAppBounds=Rect(70, 0 - 1612, 678)`, `mBounds=Rect(0, 0 - 1612, 720)`, `layoutInDisplayCutoutMode=shortEdges`.
- **Viewport**: measured saturated game surface `x=[326..1285]`, width `960 px` = exact 4:3 in `1612x720`; screenshots full-bleed with no system bars.
- **Dual overlay mode positions** (pixel audit of final screenshots; `MODE` centered on D-pad and `START` centered on face cluster in both modes):
  - `OVERLAY: INWARD` (default, 6-button): D-pad grey bbox `x=[113..381] y=[312..580]`, center `(247, 446)`, width `269 px`; overlaps left viewport edge by `56 px`. Face cluster `x=[1226..1504] y=[322..570]`, center `(1365, 446)`, width `279 px` (=159.25 dp); overlaps right viewport edge by `60 px`. Centered symmetry: D-pad is `247 px` from the left edge and face cluster is `1612-1365 = 247 px` from the right edge. `MODE` center x=`246.5`, `START` center x=`1364.5`. HUD `x=[84..314]` clears the `70 px` cutout by `14 px` and viewport by `12 px`; `MENU` `x=[1521..1597]` has `14 px` right margin.
  - `OVERLAY: BEZEL` (classic, 6-button): D-pad `x=[79..316] y=[327..564]`, center `(197.5, 445.5)`, width `238 px` (=136 dp after cutout fit); `9 px` right of cutout and `9 px` left of viewport. Face cluster `x=[1310..1588] y=[322..571]`, width `279 px`, center `(1449, 446.5)`; `24 px` gap to viewport and `23 px` right screen margin. `MODE` center x=`197.5`, `START` center x=`1448.5`; zero viewport overlap.
  - 3-button toggle: `OVERLAY: INWARD` face cluster `x=[1214..1515] y=[358..533]` width `302 px` (enlarged 60 dp A/B/C, no X/Y/Z), overlaps viewport by `72 px`; `OVERLAY: BEZEL` face cluster `x=[1298..1599] y=[358..534]` width `302 px`, gap `12 px` to viewport, zero overlap. Restoring 6-button returns exact baseline bounds.
  - Menu panel: pixels `x=[1300..1597] y=[84..685]` (gap `14 px` to viewport, `34 px` bottom margin); UI hierarchy confirms `OVERLAY: BEZEL` / `OVERLAY: INWARD` labels and clickable action bounds `[1314,496][1584,550]`. SharedPreferences verified: `<boolean name="inward_overlay" value="false"/>` after toggling to bezel, identical after `am force-stop` + relaunch (classic layout persisted), then `six_button_mode=false` while 3-button classic, then both restored `true` after toggling back to inward/6-button.
- **Touch over viewport (tap/hit-test verification)**: held input at `(350, 446)` (inside the viewport overlap region) lit the inward D-pad right arm cyan; held input at `(1273, 538)` (A button overlapping viewport edge) lit `A` blue. In classic mode held inputs at `(280, 446)` and `(1357, 538)` lit the right arm and `A` respectively. Release returned all controls neutral; zero `AndroidRuntime` errors.
- **Wakelock / 60 fps**: window flags report `fl=KEEP_SCREEN_ON LAYOUT_IN_SCREEN ...`; `screen_off_timeout=30000` ms. After `36.0 s` with no touches (`13:06:06.403` -> `13:06:42.415`), `mWakefulness=Awake`, `mHoldingDisplaySuspendBlocker=true`, `isKeyguardShowing=false`, focus remained `com.sovereign.genemu/.MainActivity`, `GenEmuPerf` advanced continuously from `frames=8040` to `frames=10140` at `59.3-60.5 fps`, and the capture remained non-black. After relaunch, steady telemetry measured `59.1-60.7 fps` and bit-identical golden CRC `crc32=0x87DBFE2D` at frame 120.
- **Device coverage**: both physical devices (Moto G 2025 `ZT4222BMWN`, Android 16/SDK 36 and BLU B160V `7040016025040287`, Android 14/SDK 34) ran the same `app-debug.apk` (9,806,252 bytes). Moto G was reconnected after the initial BLU run and passed the full dual-overlay, 3-button, persistence, touch-over-viewport, cutout-both-sides, wakelock, golden-CRC, and zero-crash checks above.
