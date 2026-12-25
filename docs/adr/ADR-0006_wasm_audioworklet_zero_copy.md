# ADR-0006: WebAssembly Zero-Copy Linear Memory & AudioWorklet Ring Buffer

- **Status**: Accepted (Locked in Phase 0)
- **Context**: Copying 300 KB RGBA frames and audio arrays across JS/WASM boundaries every frame causes GC pauses and audio crackling in browsers. Deprecated `ScriptProcessorNode` causes stutter under load.
- **Decision**: Expose raw pointers (`framebuffer_ptr()`, `audio_ptr()`) from `WasmGenEmu` into WASM linear memory for zero-copy `Uint8ClampedArray` / `Int16Array` views, and stream PCM to a dedicated `AudioWorkletProcessor` ring buffer unlocked on first user gesture.
- **Consequences**: Smooth 60 fps canvas blitting and glitch-free YM2612 FM audio in Chromium, Firefox, and Safari.
