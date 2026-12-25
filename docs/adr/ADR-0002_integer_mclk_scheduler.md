# ADR-0002: Scanline-Interleaved Integer MCLK Scheduler

- **Status**: Accepted (Locked in Phase 0)
- **Context**: Sega Genesis games rely on mid-frame VDP register/CRAM writes (e.g., *Sonic* water splits, *OutRun* road raster effects) and tight 68k/Z80/VDP synchronization. Floating-point cycle accumulators drift across x86_64, ARM64, and WASM.
- **Decision**: Drive all subsystems from a single integer `mclk_cycles: u64` counter (3,420 MCLK per scanline; 68k = MCLK/7, Z80 = MCLK/15, VDP H40 = MCLK/4). Execute active display and H-Blank phases per scanline, rendering each active scanline at the end of its active window.
- **Consequences**: Bit-exact determinism across all 3 platforms while maintaining 60+ fps headroom on mid-range ARM64 phones without cycle-by-cycle bus overhead.
