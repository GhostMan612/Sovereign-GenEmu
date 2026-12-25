# Sovereign GenEmu — Clean-Room Multi-Target Sega Genesis / Mega Drive Emulator

Sovereign GenEmu (`v1.0.0`) is an offline-first, clean-room Sega Genesis (Mega Drive) emulator powered by a single `#![forbid(unsafe_code)]`, zero-dependency Rust core (`crates/genemu-core`) targeting **Desktop (SDL2 + Headless CLI)**, **Android (Kotlin + Jetpack Compose + 16 KB ELF JNI)**, and **Web (WASM + Canvas + AudioWorklet + IndexedDB)**.

## Architecture & Workspace Layout
- `crates/genemu-core`: Zero-dependency, `#![forbid(unsafe_code)]` emulation core:
  - Motorola 68000 CPU (all 14 EA modes, BCD, MUL/DIV, exceptions, Trace, autovector IRQs, Genesis `TAS` quirk, SingleStepTests JSON harness).
  - YM7101 VDP (24 registers, 64 KB VRAM, CRAM/VSRAM, measured Normal/Shadow/Highlight LUTs, 3 DMA modes, H40/H32 scanline renderer, Planes A/B/Window, 80/64-sprite SAT, `X=0` mask, Shadow/Highlight).
  - Zilog Z80 co-processor (base/CB/ED/DD/FD/DDCB/FDCB + `IM 1` + `EI` delay, 68k `BUSREQ`/`RESET` arbitration, 9-bit `0x6000` bank register).
  - Audio: SN76489 PSG + YM2612 (OPN2) 6-channel 4-op FM synth (8 algorithms, SSG-EG, LFO, Timers A/B, Ch3 special, Ch6 DAC + panning) + stereo DC-blocking integer-ratio resampler.
  - Input & Storage: 3/6-button TH-toggle controller state machine, battery SRAM (`OddOnly`/`EvenOnly`/`Word16` with atomic temp+fsync+rename), SSF2 8-bank mapper, atomic `SGEN` v1 save states, and `SGMV` deterministic input replays.
- `crates/genemu-cli`: Headless verification CLI (`--info`, `--headless <N> --demo`, `--record`, `--replay`).
- `frontends/desktop-sdl2`: Interactive SDL2 desktop frontend (4:3 viewport, audio queue, gamepad hot-plug, `F5`/`F8` save/load, bundled clean-room demo).
- `frontends/android-jni` + `frontends/android`: 16 KB ELF page-aligned (`0x4000`) JNI bridge (`arm64-v8a` + `x86_64`) and offline-first Kotlin + Jetpack Compose app (SAF ROM picker, triple-buffered GLES 3.0 `GL_NEAREST` + CRT scanline toggle, low-latency `AudioTrack`, auto-hiding 6-button touch overlay, zero `INTERNET` / `READ_EXTERNAL_STORAGE`, `android:allowBackup="false"`).
- `frontends/web-wasm` + `frontends/web`: `wasm-bindgen` WASM bridge (`wasm32-unknown-unknown`) and Vite/TypeScript browser shell (zero-copy linear-memory `<canvas>` with memory-growth guard, `AudioWorklet` ring buffer with silent underrun, Web Gamepad API, `visibilitychange` pause/mute, 100% local IndexedDB storage).
- `assets/`: Clean-room master assets declared 1-to-1 in `manifests/assets_manifest.json` (zero unreferenced dead assets).

## Verification Gates (`G1..G7`)

### 1. Core & Hostile Audit Gate (`G1..G5`)
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 scripts/run_hostile_audit.py
```

### 2. Headless Golden CRC & Replay (`G4`, `G5`)
```bash
cargo run --release -p genemu-cli -- --headless 120 --demo
# Expected: Frames: 120 (320x224) | FB CRC32: 0x87DBFE2D
```

### 3. Desktop SDL2 Frontend (`WO-006`)
```bash
cargo build --release --manifest-path frontends/desktop-sdl2/Cargo.toml
./frontends/desktop-sdl2/target/release/genemu-desktop --demo --frames 15
```

### 4. Android 16 KB ELF + APK Gate (`G6`, `WO-010`)
```bash
RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384" \
  cargo build --release --manifest-path frontends/android-jni/Cargo.toml --target aarch64-linux-android
mkdir -p frontends/android/app/src/main/jniLibs/arm64-v8a
cp frontends/android-jni/target/aarch64-linux-android/release/libgenemu_android_jni.so \
   frontends/android/app/src/main/jniLibs/arm64-v8a/libgenemu_android_jni.so
bash scripts/verify_android_16kb.sh frontends/android/app/src/main/jniLibs
cd frontends/android && ./gradlew testDebugUnitTest assembleDebug assembleRelease
```

### 5. WebAssembly + Vite Frontend (`G7`, `WO-011`)
```bash
cargo check --manifest-path frontends/web-wasm/Cargo.toml --target wasm32-unknown-unknown
cargo test --manifest-path frontends/web-wasm/Cargo.toml
wasm-pack build frontends/web-wasm --target web --release --out-dir ../web/src/pkg
cd frontends/web && npm install && npm run build
```

## Documentation & Evidence
- Constitution: `AGENTS.md`
- Master Plan & ADRs: `docs/00_MASTER_PLAN_INDEX.md`, `docs/adr/ADR-0001..0006.md`, `docs/blueprints/01..08`
- Work Orders: `work_orders/WO-001.md` through `work_orders/WO-012.md`
- Complete Gate Evidence (`G1..G7`): `docs/VERIFICATION_EVIDENCE.md`
