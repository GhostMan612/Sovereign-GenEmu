# Blueprint 05 — I/O Controllers & Cartridge Mappers

## 1. 3-Button & 6-Button Controller State Machine
```rust
pub struct ControllerPort {
    pub pad_type: PadType,        // ThreeButton | SixButton
    pub data_latch: u8,           // Last value written to DATA port
    pub ctrl: u8,                 // Pin direction register (bit 6 = TH dir)
    pub buttons: u16,             // Active-high host bitmask (0x0FFF)
    pub step: u8,                 // 6-button TH toggle step (0..=7)
    pub timeout_lines: u8,        // Resets step = 0 after 25 idle scanlines
}
```
- **TH Rising/Falling Edge Detection**: On write to `DATA`, if `ctrl & 0x40 != 0` and `(old_th ^ new_th) != 0`:
  - Increment `step = (step + 1).min(7)` on 6-button pads and reload `timeout_lines = 25`.
- **Read `DATA`**:
  - Return `(data_latch & ctrl) | (input_pins & !ctrl)`.
  - Input pins are **active-low** (`0` = pressed, `1` = released).
  - Step 5 (`TH=0`) returns `bits 3..0 = 0b0000` (4-zero 6-button detection signature).
  - Step 6 (`TH=1`) returns `bits 3..0 = [Mode, X, Y, Z]` (active-low).
  - Step 7 (`TH=0`) returns `bits 3..0 = 0b1111`.

## 2. Cartridge Mappers
1. **Flat ROM (<= 4 MB)**: Direct read `rom[addr]`.
2. **Battery SRAM (`0x1B0..0x1B1 == b"RA"`)**:
   - Mapped into `0x200000..0x3FFFFF` whenever `rom.len() <= 0x200000` OR `sram_ctrl & 1 != 0`.
   - Respect byte-lane mode in header byte `0x1B2` (`0xF8` odd bytes, `0xF0` even bytes, `0xE0` 16-bit words).
   - Mark `sram_dirty = true` on every write.
3. **SSF2 Bank Mapper (`> 4 MB` ROMs)**:
   - 8 x 512 KB banks (`banks[0] = 0` fixed, `banks[1..=7]` writable via odd bytes `0xA130F3..0xA130FF`).
   - Physical ROM offset = `((banks[(addr >> 19) as usize] as usize) << 19) | ((addr as usize) & 0x7_FFFF)`.
