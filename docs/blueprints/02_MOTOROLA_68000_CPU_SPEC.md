# Blueprint 02 — Motorola 68000 CPU Core Specification

## 1. Register File & Status Flags
```rust
pub struct M68k {
    pub d: [u32; 8],
    pub a: [u32; 8],     // a[7] is active SP (USP in user mode, SSP in supervisor mode)
    pub usp: u32,
    pub ssp: u32,
    pub pc: u32,
    pub sr: u16,         // [15]T [13]S [10:8]I2..I0 [4]X [3]N [2]Z [1]V [0]C
    pub pending_irq: u8,
    pub stopped: bool,
    pub genesis_tas_quirk: bool,
    pub cycles: u64,
}
```
- **Reset Vector Initialization**: On hard reset, `sr = 0x2700` (Supervisor=1, IPL Mask=7), `ssp = bus.read_u32_be(0x000000)`, `a[7] = ssp`, `pc = bus.read_u32_be(0x000004)`.
- **Supervisor Switching (`set_sr(new_sr)`)**: Always mask with `0xA71F`. If `(old_sr ^ new_sr) & 0x2000 != 0`: swap `a[7]` with `usp` (entering supervisor) or `ssp` (leaving supervisor).

## 2. All 14 Effective Addressing Modes
| Mode | Reg | Format | Notes |
| :--- | :--- | :--- | :--- |
| `000` | `0..7` | `Dn` | Data register direct |
| `001` | `0..7` | `An` | Address register direct (`.B` illegal; `.W` writes sign-extend to 32-bit!) |
| `010` | `0..7` | `(An)` | Indirect |
| `011` | `0..7` | `(An)+` | Postincrement (`+2` when `reg == 7 && size == Byte`) |
| `100` | `0..7` | `-(An)` | Predecrement (`-2` when `reg == 7 && size == Byte`) |
| `101` | `0..7` | `(d16, An)` | `An + sign_ext(i16)` |
| `110` | `0..7` | `(d8, An, Xn)` | Ext word: `[15]D/A [14:12]Reg [11]W/L [7:0]d8` |
| `111` | `000` | `(xxx).W` | Sign-extended 16-bit absolute |
| `111` | `001` | `(xxx).L` | 32-bit absolute |
| `111` | `010` | `(d16, PC)` | PC at extension word + `d16` |
| `111` | `011` | `(d8, PC, Xn)` | PC at extension word + `d8` + index |
| `111` | `100` | `#imm` | `.B` = low byte of 16-bit ext word, `.W` = 16-bit, `.L` = 32-bit |

## 3. Complete Opcode Group Matrix & Subtle Flag Rules
- **Group `0x0`**: `ORI`, `ANDI`, `SUBI`, `ADDI`, `EORI`, `CMPI` (plus `to CCR`/`to SR` variants), `BTST/BCHG/BCLR/BSET` (dynamic & static), `MOVEP`.
- **Group `0x1`/`0x2`/`0x3`**: `MOVE.B`, `MOVE.L`/`MOVEA.L`, `MOVE.W`/`MOVEA.W`. (`MOVEA` never modifies CCR flags; `MOVE` sets `N, Z`, clears `V, C`, leaves `X` unchanged.)
- **Group `0x4`**: `NEGX`, `CLR`, `NEG`, `NOT`, `NBCD`, `SWAP`, `PEA`, `EXT`, `MOVEM`, `TST`, `TAS`, `ILLEGAL`, `TRAP`, `LINK`, `UNLK`, `MOVE USP`, `RESET`, `NOP`, `STOP`, `RTE`, `RTS`, `TRAPV`, `RTR`, `JSR`, `JMP`, `CHK`, `LEA`, `MOVE from/to SR/CCR`.
- **Group `0x5`**: `ADDQ`, `SUBQ` (`0` encodes `8`; targeting `An` operates as 32-bit without modifying flags), `Scc`, `DBcc` (always 16-bit counter; decrements only if condition is FALSE, branches if result != `-1`).
- **Group `0x6`**: `BRA`, `BSR`, `Bcc` (8-bit disp, or 16-bit ext word when low byte == `0x00`).
- **Group `0x7`**: `MOVEQ` (sign-extends 8-bit imm to 32-bit `Dn`, sets `N/Z`, clears `V/C`).
- **Group `0x8`**: `OR`, `SBCD`, `DIVU`, `DIVS` (32/16 -> quotient in low 16 bits, remainder in high 16 bits; remainder takes dividend sign in `DIVS`; overflow sets `V=1, C=0` and leaves `Dn` untouched).
- **Group `0x9`/`0xD`**: `SUB/SUBA/SUBX`, `ADD/ADDA/ADDX` (`ADDX`/`SUBX` preserve `Z` when result == 0, clear `Z` when result != 0).
- **Group `0xB`**: `CMP`, `CMPA` (sign-extends `.W` src to 32-bit), `CMPM`, `EOR`.
- **Group `0xC`**: `AND`, `ABCD`, `EXG`, `MULU`, `MULS` (16x16 -> 32-bit, clears `V/C`).
- **Group `0xE`**: `ASL/ASR/LSL/LSR/ROL/ROR/ROXL/ROXR` (register count modulo 64; memory EA shifts by 1 bit only).
- **Group `0xA`/`0xF`**: Line 1010 (Vector 10) and Line 1111 (Vector 11) exceptions.

## 4. SingleStepTests/m68000 Verification Harness (`WO-003`)
- Integration test `crates/genemu-core/tests/m68k_sst.rs` reads `SST_M68K_DIR` env var (skips gracefully if unset in offline dev, mandatory in full QA).
- Sets `cpu.genesis_tas_quirk = false`, loads initial registers/RAM, executes 1 instruction, asserts bit-exact `d0..d7`, `a0..a7`, `usp`, `ssp`, `pc`, `sr`, and modified RAM bytes.
