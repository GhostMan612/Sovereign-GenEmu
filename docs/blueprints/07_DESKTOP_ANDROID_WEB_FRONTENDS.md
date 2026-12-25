# Blueprint 07 — Desktop, Android & Web Frontend Engineering Blueprints

## 1. Desktop (`frontends/desktop-sdl2` + `crates/genemu-cli`)
- **CLI**: Zero GUI dependencies; drives CI headless golden-frame and replay checks.
- **SDL2**: `960x672` default (3x integer scale), `SDL_PIXELFORMAT_ABGR8888` streaming texture, audio-queue backpressure pacing, keyboard + SDL GameController bindings, `F5`/`F8` quick save/load.

## 2. Android (`frontends/android` + `frontends/android-jni`)
- **Native Build**:
  ```bash
  RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"     cargo ndk -t arm64-v8a -o frontends/android/app/src/main/jniLibs build --release -p genemu-android-jni
  ```
- **JNI Bridge (`frontends/android-jni/src/lib.rs`)**: Opaque `jlong` pointer lifecycle (`nativeCreate`/`nativeDestroy`), zero-copy `ByteBuffer` RGBA blit, `jshortArray` PCM drain.
- **Kotlin + Compose UI**:
  - `AndroidManifest.xml`: Zero `INTERNET`, zero `READ_EXTERNAL_STORAGE`, `android:allowBackup="false"`.
  - SAF `OpenDocument` ROM picker; Room/DataStore metadata cache of ROM titles & CRC32s.
  - Dedicated `EmuThread` blitting to `SurfaceView` (GLES3 `GL_NEAREST`) + `AudioTrack` (`PERFORMANCE_MODE_LOW_LATENCY`).
  - Auto-hiding translucent 6-button touch overlay when Bluetooth HID gamepad is active.
  - Physical target: **Motorola Moto G (2025)** (`arm64-v8a`), `< 8 ms` frame budget, 60.0 fps sustained.

## 3. WebAssembly (`frontends/web` + `frontends/web-wasm`)
- **Build**: `wasm-pack build frontends/web-wasm --target web --release --out-dir ../web/src/pkg`
- **Zero-Copy Canvas**: Wrap `wasm.memory.buffer` at `wasm.framebuffer_ptr()` into `Uint8ClampedArray` -> `ImageData` -> `ctx.putImageData()`.
- **`AudioWorklet` (`frontends/web/audio-worklet.js`)**: Dedicated ring buffer (8,192 stereo frames) fed via `MessagePort` (or `SharedArrayBuffer`) from `requestAnimationFrame` loop; unlocks `AudioContext` on first pointer/key event.
- **Persistence**: Local-only file drop + `IndexedDB` for `.srm` and `.sgen` slots.
