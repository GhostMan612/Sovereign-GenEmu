# Blueprint 06 — Cross-Platform ABI, Save States & Replay Format

## 1. Unified Core ABI (`genemu-core`)
- `GenEmu::new(sample_rate: u32) -> Self`
- `load_rom(&mut self, rom_bytes: &[u8]) -> Result<RomHeader, GenEmuError>`
- `reset(&mut self, hard: bool)`
- `set_input(&mut self, port: usize, buttons: u16)`
- `step_frame(&mut self) -> FrameGeometry`
- `framebuffer_rgba(&self) -> &[u8]` (RGBA8888, active `width * height * 4` bytes)
- `framebuffer_crc32(&self) -> u32`
- `drain_audio_i16(&mut self, out: &mut [i16]) -> usize`
- `save_state(&self) -> Result<Vec<u8>, GenEmuError>`
- `load_state(&mut self, data: &[u8]) -> Result<(), GenEmuError>`

## 2. `SGEN` v1 Binary Save-State Format
- **24-Byte Header (Little-Endian)**:
  - `0x00..0x04`: Magic `b"SGEN"`
  - `0x04..0x08`: `version: u32 = 1`
  - `0x08`: `region: u8` (`0=NtscU, 1=NtscJ, 2=Pal`)
  - `0x09..0x0C`: `reserved: [u8; 3]`
  - `0x0C..0x10`: `rom_crc32: u32`
  - `0x10..0x14`: `payload_len: u32`
  - `0x14..0x18`: `payload_crc32: u32`
- **Payload Order (Little-Endian, Zero External Serde Crate Required)**:
  `Frame/Clock -> M68k -> Bus/SRAM/Banks -> VDP -> Z80 -> PSG -> YM2612 -> I/O Ports`.
- **Atomic Load Invariant**: Decode entire payload into a temporary struct and verify header + length + CRC32 BEFORE overwriting `self`.

## 3. `SGMV` Deterministic Input Replay Format
- **16-Byte Header**: `b"SGMV"`, `version: u32 = 1`, `rom_crc32: u32`, `region: u8`, `reserved: [u8; 3]`.
- **Body**: `N` frames of `(p1: u16, p2: u16)` little-endian (4 bytes/frame; 1 hour @ 60 fps = 864 KB).
- Used by `genemu-cli --replay <file.sgmv> <rom>` to prove identical video/audio CRC32 across Desktop, Android, and Web.
