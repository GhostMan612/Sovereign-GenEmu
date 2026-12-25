# Blueprint 04 — Audio Subsystem (Z80 + SN76489 PSG + YM2612 FM)

## 1. Zilog Z80 Co-Processor (`crates/genemu-core/src/audio/z80.rs`)
- **State**: `a, f, b, c, d, e, h, l`, shadow `af', bc', de', hl'`, `ix, iy, sp, pc`, `i, r`, `iff1, iff2`, `im`, `halted`, `irq_line`.
- **Prefixes**: Base, `CB`, `ED`, `DD`, `FD`, `DDCB`, `FDCB`.
- **Genesis Integration**:
  - Runs at `MCLK / 15` only when `!bus_req && !in_reset`.
  - When `68k` asserts `RESET` (`0xA11200 = 0x0000`), Z80 resets `PC = 0, IFF1 = 0, IFF2 = 0, IM = 0, I = 0, R = 0` AND resets YM2612 registers.
  - Verified against public `zexdoc` test suite in `WO-007`.

## 2. SN76489 PSG (`crates/genemu-core/src/audio/psg.rs`)
- **Clock**: Ticks at `MCLK / 240` (`~223,721.56 Hz` NTSC).
- **3 Tone Channels**: 10-bit `tone_reg` (`0` or `1` outputs constant `+1` for PCM tricks), 10-bit countdown, polarity flip on `0`.
- **1 Noise Channel**: `control & 3` selects rate (`0`=/16, `1`=/32, `2`=/64, `3`=Ch2 tone divider); bit 2 selects White Noise (`1`, 16-bit LFSR feedback `parity(lfsr & 0x0009)`) vs. Periodic Noise (`0`, feedback `lfsr & 1`). LFSR resets to `0x8000` on any noise-register write.
- **Volume Table (16 entries, 2 dB/step)**:
  `[8191, 6507, 5168, 4105, 3261, 2590, 2057, 1634, 1298, 1031, 819, 651, 517, 411, 326, 0]`

## 3. YM2612 (OPN2) FM Synthesizer (`crates/genemu-core/src/audio/ym2612.rs`)
- **Native Sample Rate**: `MCLK / (7 * 144)` (`~53,267 Hz` NTSC).
- **6 Channels x 4 Operators (Slots `0, 2, 1, 3` in register order `$30..$9E`)**:
  - `$30..$3E`: `DT1` (bits 6..4, 3-bit detune), `MUL` (bits 3..0, 0=x0.5, 1..15=x1..x15).
  - `$40..$4E`: `TL` (bits 6..0, 7-bit total attenuation, 0.75 dB/step).
  - `$50..$5E`: `RS` (bits 7..6, key scale), `AR` (bits 4..0, attack rate).
  - `$60..$6E`: `AM` (bit 7, LFO AM enable), `D1R` (bits 4..0, decay 1 rate).
  - `$70..$7E`: `D2R` (bits 4..0, sustain/decay 2 rate).
  - `$80..$8E`: `D1L/SL` (bits 7..4, sustain level; `15` maps to `31`), `RR` (bits 3..0, release rate).
  - `$90..$9E`: `SSG-EG` (bit 3 enable, bits 2..0 attack/alternate/hold).
  - `$A0..$A6`: Channel `F-Num` (11-bit) + `Block` (3-bit) (**latch `$A4` high byte first, commit on `$A0` low byte write!**).
  - `$A8..$AE`: Channel 3 Special Mode per-operator `F-Num`/`Block`.
  - `$B0..$B2`: `FB` (bits 5..3, Op1 feedback), `ALG` (bits 2..0, 8 FM algorithms).
  - `$B4..$B6`: `L` (bit 7), `R` (bit 6), `AMS` (bits 5..4), `FMS` (bits 2..0).
  - `$28`: Key On/Off (`bits 7..4` = Op4..Op1 key-on mask, `bits 2..0` = channel `0,1,2, 4,5,6`).
  - `$2A` / `$2B`: Channel 6 8-bit unsigned PCM DAC data and enable (`bit 7`).
- **8 FM Algorithms**:
  - `0`: `1 -> 2 -> 3 -> 4` (carrier: 4)
  - `1`: `(1 + 2) -> 3 -> 4` (carrier: 4)
  - `2`: `(1 + (2 -> 3)) -> 4` (carrier: 4)
  - `3`: `((1 -> 2) + 3) -> 4` (carrier: 4)
  - `4`: `(1 -> 2) + (3 -> 4)` (carriers: 2, 4)
  - `5`: `1 -> (2 + 3 + 4)` (carriers: 2, 3, 4)
  - `6`: `(1 -> 2) + 3 + 4` (carriers: 2, 3, 4)
  - `7`: `1 + 2 + 3 + 4` (carriers: 1, 2, 3, 4)

## 4. Resampler & DC Blocker (`resampler.rs`)
- Mix YM2612 stereo (`L`, `R`) + PSG mono (`psg >> 1`) into `f32` stereo pair.
- Apply 1-pole DC blocker per channel: `y = x - prev_x + 0.995 * prev_y`.
- Resample from native `53,267 Hz` (NTSC) / `52,781 Hz` (PAL) to `sample_rate` (`44,100 Hz`) via phase-accumulator linear/cubic interpolation and clamp to `i16`.
