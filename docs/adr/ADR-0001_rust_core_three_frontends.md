# ADR-0001: Single Zero-Dependency Rust Core with Three Thin Frontends

- **Status**: Accepted (Locked in Phase 0)
- **Context**: Sovereign GenEmu must ship on Desktop (Windows/Linux/macOS), Android (`arm64-v8a`), and Web (Browser/WASM) with identical emulation accuracy and zero duplicated hardware logic.
- **Decision**: Implement 100% of Sega Genesis hardware emulation in `crates/genemu-core` using pure Rust (Edition 2021) with `#![forbid(unsafe_code)]` and zero external dependencies. Frontends (`desktop-sdl2`, `android-jni` + Kotlin/Compose, `web-wasm` + TypeScript) are strictly thin I/O shells calling `GenEmu::step_frame()`.
- **Consequences**:
  - `cargo test --workspace` validates the exact core logic used on all 3 platforms offline in seconds.
  - Bounds-checked Rust slices eliminate buffer overflows in VRAM/CRAM/68k bus indexing.
  - Native platform crates (`sdl2`, `jni`, `wasm-bindgen`) stay isolated outside the default workspace so core CI never breaks on missing OS SDKs.
