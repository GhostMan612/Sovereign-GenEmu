# Blueprint 01 — Master Clock Scheduler & Memory Bus

## 1. Exact Hardware Clock Ratios
- **NTSC Master Clock**: `53,693,175 Hz` | **PAL Master Clock**: `53,203,424 Hz`
- **Scanline Duration**: `3,420 MCLK` cycles (`2,560 MCLK` active display + `860 MCLK` H-Blank)
- **Frame Duration**:
  - NTSC: `262 * 3,420 = 896,040 MCLK` (~59.9227 Hz)
  - PAL: `313 * 3,420 = 1,070,460 MCLK` (~49.7015 Hz)
- **Subsystem Dividers**:
  - `M68k`: `MCLK / 7` (`488.57` cycles/line)
  - `Z80`: `MCLK / 15` (`228.00` cycles/line)
  - `YM2612`: `MCLK / (7 * 144) = MCLK / 1008` (~`3.3928` FM samples/line)
  - `SN76489 PSG`: `MCLK / (15 * 16) = MCLK / 240` (`14.25` PSG ticks/line)

## 2. Deterministic Scanline Scheduler
```rust
pub struct MasterClock {
    pub mclk_total: u64,
    pub m68k_rem: u32,
    pub z80_rem: u32,
    pub fm_rem: u32,
    pub psg_rem: u32,
}
```
On each scanline `0..region.scanlines()`:
1. **Active Window (`2,560 MCLK`)**: Clear `H-Blank` bit in VDP status. Step M68k (unless halted by VDP 68k->VRAM DMA), Z80 (if `!bus_req && !reset`), YM2612, and PSG in lockstep.
2. **Active Line Render (`line < active_height`)**:
   - Call `vdp.render_scanline(line, &mut framebuffer)`.
   - Decrement VDP H-Int counter; if it underflows from `0 -> 0xFF`, reload from `reg[$0A]` and assert 68k Level 4 IRQ if `reg[$00].IE1 == 1`.
3. **V-Blank Trigger (`line == active_height`)**:
   - Set VDP `VB` and `VINT` status bits.
   - Assert 68k Level 6 IRQ if `reg[$01].IE0 == 1`.
   - Assert Z80 `INT` line (auto-cleared after 1 scanline / 228 Z80 cycles).
4. **H-Blank Window (`860 MCLK`)**: Set `H-Blank` bit in VDP status; step M68k, Z80, YM2612, and PSG.
5. **Controller Timeout**: Tick 6-button pad idle scanline counters on Ports 1 & 2.

## 3. Full 68000 24-Bit Memory Map (`addr & 0x00FF_FFFF`)
| Address Range | Read Behavior | Write Behavior |
| :--- | :--- | :--- |
| `0x000000 - 0x3FFFFF` | Banked ROM (or SRAM at `0x200000..0x3FFFFF` if `sram_mapped`) | Writes to SRAM if `sram_mapped && !sram_write_protect`; ignored on ROM |
| `0x400000 - 0x9FFFFF` | Open bus (`0xFF`) | Ignored |
| `0xA00000 - 0xA0FFFF` | If Z80 `bus_granted`: `0x0000..0x3FFF` -> 8 KB Z80 RAM (mirrored), `0x4000..0x5FFF` -> YM2612 status (`& 3`). Else `0xFF`. | If Z80 `bus_granted`: routes to Z80 RAM or YM2612 ports `0..3`. |
| `0xA10000 - 0xA1001F` | I/O registers (`0x01` Version, `0x03/05/07` Data, `0x09/0B/0D` Ctrl). Word read mirrors low byte into high byte. | Writes to Data/Ctrl registers (odd byte or low byte of word). |
| `0xA11100 - 0xA11101` | Z80 `BUSREQ` status: bit 8 (`0x0100`) is `0` when 68k owns bus, `1` when Z80 is running. | Write bit 8 (`0x0100`) = `1` to request bus, `0` to release. |
| `0xA11200 - 0xA11201` | Undefined/open bus | Write bit 8 (`0x0100`) = `0` to hold Z80+YM2612 in reset, `1` to release. |
| `0xA130F1` | Open bus | Bit 0: `sram_mapped`, Bit 1: `sram_write_protect`. |
| `0xA130F3 - 0xA130FF` | Open bus | Odd bytes set SSF2 512 KB banks `1..=7` (`bank_idx = ((addr - 0xA130F1) >> 1) as usize`). |
| `0xA14000 - 0xA14003` | Open bus | TMSS register (no-op when Version revision = `0x0`). |
| `0xC00000 - 0xDFFFFF` (mask `0xE700E0 == 0xC00000`) | `0x00/02` VDP Data, `0x04/06` VDP Status, `0x08..0x0E` HV Counter | `0x00/02` VDP Data, `0x04/06` VDP Control, `0x11/13/15/17` SN76489 PSG |
| `0xE00000 - 0xFFFFFF` | 64 KB 68000 Work RAM (`addr & 0xFFFF`) | 64 KB 68000 Work RAM (`addr & 0xFFFF`) |

## 4. Z80 16-Bit Memory Map (`0x0000..0xFFFF`)
- `0x0000..0x3FFF`: 8 KB Z80 RAM (`addr & 0x1FFF`).
- `0x4000..0x5FFF`: YM2612 ports (`addr & 3`: `0`=Addr0/Status, `1`=Data0, `2`=Addr1, `3`=Data1).
- `0x6000..0x60FF`: 9-bit serial 68k bank shift register: `bank = (bank >> 1) | ((u32::from(val & 1)) << 8)`.
- `0x7F11`: SN76489 PSG write port.
- `0x8000..0xFFFF`: 32 KB window into 68k space at `(bank << 15) | u32::from(addr & 0x7FFF)` (reads from 68k Work RAM `0xE00000..0xFFFFFF` return `0xFF` per hardware).
