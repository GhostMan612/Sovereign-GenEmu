# Blueprint 03 — YM7101 VDP & Scanline Raster Renderer

## 1. Memory & Measured Hardware Color LUTs
- **VRAM**: `[u8; 65536]` (64 KB)
- **CRAM**: `[u16; 64]` (9-bit `0000_BBB0_GGG0_RRR0`)
- **VSRAM**: `[u16; 40]` (10-bit vertical scroll words)
- **Measured CRAM 3-bit Channel Curves**:
  - `NORMAL[8]    = [0, 52, 87, 116, 144, 172, 206, 255]`
  - `SHADOW[8]    = [0, 29, 52, 70, 87, 101, 116, 130]`
  - `HIGHLIGHT[8] = [130, 144, 158, 172, 187, 206, 228, 255]`

## 2. Control Port (`0xC00004`) & Status Register
### Status Register Read (`0xC00004`)
| Bit | Flag | Semantics |
| ---: | :--- | :--- |
| 9 | `FIFO_EMPTY` | `1` when write FIFO empty |
| 8 | `FIFO_FULL` | `1` when write FIFO full |
| 7 | `VINT` | `1` when V-Int occurred (cleared on status read or V-Int ack) |
| 6 | `SOVR` | `1` when >20 (H40) or >16 (H32) sprites on a scanline (cleared on status read) |
| 5 | `SCOL` | `1` when two non-transparent sprite pixels overlap (cleared on status read) |
| 4 | `ODD` | Odd/even interlace frame flag |
| 3 | `VB` | `1` during V-Blank (or when `DISP == 0`) |
| 2 | `HB` | `1` during H-Blank |
| 1 | `DMA` | `1` while DMA is active |
| 0 | `PAL` | `1` on PAL, `0` on NTSC |

### 32-Bit Command Word Decoding
- `CD3..CD0` target codes: `0x0` VRAM Read, `0x1` VRAM Write, `0x3` CRAM Write, `0x4` VSRAM Read, `0x5` VSRAM Write, `0x8` CRAM Read.
- `CD5 == 1 && reg[1] & 0x10 != 0`: Trigger DMA.
- Reading status or reading/writing data port (`0xC00000`) ALWAYS resets `control_pending = false`.

## 3. Three Hardware DMA Modes
1. **68k -> VDP (`reg[$17] & 0x80 == 0`)**:
   - `len = ((reg[$14] as u32) << 8) | (reg[$13] as u32)` (`0` means `65536` words).
   - `src_high = (reg[$17] as u32 & 0x7F) << 17`, `src_low = (((reg[$16] as u32) << 8) | (reg[$15] as u32)) << 1`.
   - Each word transfer reads `bus.read_u16_be(src_high | (src_low & 0x1FFFF))` (**128 KB wrap!**), writes to VDP target (`VRAM`/`CRAM`/`VSRAM`), advances `addr += reg[$0F]`, `src_low = (src_low + 2) & 0x1FFFF`.
2. **VRAM Fill (`reg[$17] & 0xC0 == 0x80`)**:
   - Armed by control command; triggered by next Data Port write `val`.
   - Writes `val as u8` to `VRAM[addr]`, then repeats `len` times: `addr += reg[$0F]`, `VRAM[addr ^ 1] = (val >> 8) as u8`.
3. **VRAM Copy (`reg[$17] & 0xC0 == 0xC0`)**:
   - `src = ((reg[$16] as u16) << 8) | (reg[$15] as u16)`.
   - Repeats `len` times: `VRAM[addr ^ 1] = VRAM[src ^ 1]`, `src = src.wrapping_add(1)`, `addr = addr.wrapping_add(reg[$0F] as u16)`.

## 4. Scanline Composition & Sprite Rules
- **Display Disabled (`reg[$01] & 0x40 == 0`)**: Fill entire scanline with Backdrop color `CRAM[reg[$07] & 0x3F]`.
- **Plane Size (`reg[$10]`)**: Width/Height in tiles = `32` (`00`), `64` (`01`), `128` (`11`).
- **H-Scroll (`reg[$0B]` bits 1..0)**:
  - `00` Full: table offset `0`
  - `10` Cell: table offset `(line & !7) * 4`
  - `11` Line: table offset `line * 4`
  - Plane A = word at `hscroll_base + offset`, Plane B = word at `hscroll_base + offset + 2` (masked to 10 bits).
- **V-Scroll (`reg[$0B]` bit 2)**: `0` Full (`VSRAM[0]`/`VSRAM[1]`), `1` 2-Cell (`VSRAM[col*2]`/`VSRAM[col*2+1]`).
- **Sprites**:
  - Each SAT entry is 8 bytes: `Y (10b, offset -128)`, `Size (W 1..4, H 1..4 tiles)`, `Link (7b)`, `Attr (Pri, Pal, VFlip, HFlip, Tile 11b)`, `X (9b, offset -128)`.
  - Enforce **20 sprites/line (H40)** or **16 (H32)**, **320 sprite pixels/line (H40)** or **256 (H32)**, and **X == 0 sprite masking**.
  - Composite back-to-front: `Backdrop -> B_lo -> A/W_lo -> Spr_lo -> B_hi -> A/W_hi -> Spr_hi`, then apply Shadow/Highlight LUT if `reg[$0C] & 0x08 != 0`.
