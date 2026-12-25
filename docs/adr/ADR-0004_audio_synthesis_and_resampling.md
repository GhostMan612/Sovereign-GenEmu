# ADR-0004: Native-Rate YM2612/PSG Synthesis with DC Blocker & Resampler

- **Status**: Accepted (Locked in Phase 0)
- **Context**: YM2612 natively outputs at ~53,267 Hz (NTSC) while host audio devices run at 44,100 Hz or 48,000 Hz. Running YM2612 at host rate directly causes FM aliasing and detuned envelopes/timers.
- **Decision**: Clock YM2612 and SN76489 at their exact MCLK-derived native rates, mix in a 32-bit stereo accumulator, apply a 1-pole high-pass DC-blocking filter (`R = 0.995`), and resample to host sample rate (default 44,100 Hz) into an interleaved `i16` ring buffer.
- **Consequences**: Authentic FM timbre, crisp Channel 6 DAC percussion, and zero DC pop artifacts.
