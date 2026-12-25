# Sovereign GenEmu — Complete End-to-End God-Tier Master Plan

**Project**: Sovereign GenEmu (`sovereign-genemu`)  
**Core**: Clean-room zero-dependency Rust (`crates/genemu-core`, `#![forbid(unsafe_code)]`)  
**Targets**: Desktop (SDL2 + CLI), Android (Kotlin + Jetpack Compose + 16 KB ELF JNI), Web (WASM + Canvas + AudioWorklet)  

## Package Map

### A. Governance & ADRs (`docs/adr/`)
- `AGENTS.md` — Repo-wide coding agent constitution & hard invariants.
- `docs/adr/ADR-0001_rust_core_three_frontends.md` — Single zero-dependency Rust core + 3 thin shells.
- `docs/adr/ADR-0002_integer_mclk_scheduler.md` — Deterministic integer MCLK scanline-interleaved scheduler.
- `docs/adr/ADR-0003_m68k_dispatch_and_tas_quirk.md` — 65,536-entry static M68k decode & Genesis `TAS` quirk.
- `docs/adr/ADR-0004_audio_synthesis_and_resampling.md` — Fixed/float YM2612+PSG mixer, DC blocker, resampler.
- `docs/adr/ADR-0005_android_16kb_saf_zero_internet.md` — Android 16 KB ELF alignment, SAF-only, zero `INTERNET`.
- `docs/adr/ADR-0006_wasm_audioworklet_zero_copy.md` — WASM linear memory zero-copy + `AudioWorklet` ring buffer.

### B. Deep Hardware & Architecture Blueprints (`docs/blueprints/`)
- `01_MCLK_SCHEDULER_AND_BUS.md` — Master clock tree, scanline execution loop, 68k/Z80 memory maps, BUSREQ/RESET, TMSS, SRAM & SSF2 mappers.
- `02_MOTOROLA_68000_CPU_SPEC.md` — Full M68k register file, all 14 EA modes, opcode groups, CCR truth tables, exceptions, interrupts, SingleStepTests harness.
- `03_YM7101_VDP_RASTER_SPEC.md` — All 24 VDP registers, VRAM/CRAM/VSRAM, RGB333/Shadow/Highlight LUTs, 32-bit latch, 3 DMA modes, scanline renderer, sprite limits.
- `04_AUDIO_Z80_PSG_YM2612_SPEC.md` — Z80 core, SN76489 PSG (volume LUT + LFSR), YM2612 (24 operators, 8 algorithms, SSG-EG, LFO, Ch3 special, Ch6 DAC), resampler.
- `05_IO_CONTROLLERS_AND_MAPPERS.md` — I/O ports, 3-button truth table, 6-button 8-step TH state machine + 25-line timeout, host bindings.
- `06_ABI_SAVESTATES_AND_REPLAYS.md` — Core Rust/JNI/WASM ABI, `SGEN` v1 byte layout, `.srm` atomic persistence, `SGMV` input replay format.
- `07_DESKTOP_ANDROID_WEB_FRONTENDS.md` — Full engineering blueprints for Desktop SDL2, Android Kotlin+Compose+JNI (Moto G 2025 target), and Web WASM+AudioWorklet.
- `08_CLEAN_ROOM_QA_AND_HOSTILE_AUDIT.md` — Clean-room verification gates `G1..G7`, open-source test ROM matrix, fuzzing, Phase 5 Hostile Audit protocol.

### C. Standalone Agent-Executable Work Orders (`work_orders/`)
- `WO-001.md` — Phase 1 Seed Slice: Core Scaffold, ROM Parser, Bus Skeleton, CLI & CI Gate
- `WO-002.md` — Motorola 68000 Core Part 1: State, 14 EA Modes, ALU/Logic/Move/Control
- `WO-003.md` — Motorola 68000 Core Part 2: BCD, MUL/DIV, Exceptions, IRQs & SingleStepTests Gate
- `WO-004.md` — YM7101 VDP Core Part 1: 24 Registers, VRAM/CRAM/VSRAM, Latch & 3 DMA Modes
- `WO-005.md` — YM7101 VDP Core Part 2: Scanline Renderer, Planes, Sprites, S/H & Homebrew Golden CRC
- `WO-006.md` — Input State Machine (3/6-Button TH) & Desktop SDL2 Interactive Frontend
- `WO-007.md` — Zilog Z80 Co-Processor, Bus Arbitration & SN76489 PSG Audio
- `WO-008.md` — YM2612 (OPN2) 6-Channel FM Synth, Ch6 DAC, Ch3 Special & Stereo Resampler
- `WO-009.md` — Cartridge SRAM, SSF2 Mapper, Full `SGEN` Save States & `SGMV` Replay Determinism
- `WO-010.md` — Android Native Frontend (Kotlin + Compose + 16 KB ELF JNI + Moto G 2025 Gate)
- `WO-011.md` — WebAssembly Frontend (`wasm-bindgen` + Canvas + `AudioWorklet` + IndexedDB)
- `WO-012.md` — Phase 4 UX Restraint Pass & Phase 5 Hostile Read-Only Audit Remediation

### D. Machine-Readable Contracts, Audit Scripts & Scaffolds
- `manifests/`: `emulator_contract.json`, `assets_manifest.json`, `verification_matrix.json`, `work_order_graph.json`
- `scripts/`: `verify_android_16kb.sh`, `run_hostile_audit.py`
- `crates/`: `genemu-core` (zero-dep Rust core scaffold), `genemu-cli` (headless test runner)
- `frontends/`: starter skeletons for `desktop-sdl2`, `android-jni`, `web-wasm`, and `web/audio-worklet.js`
