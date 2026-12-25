//! Zilog Z80 documented instruction verification suite (`G3_Z80_ZEXDOC`, `WO-007`).

use genemu_core::audio::z80::{Z80Bus, F_C, F_H, F_N, F_PV, F_S, F_Z, Z80};

struct FlatZ80Bus {
    ram: Vec<u8>,
    io_ports: [u8; 256],
}

impl FlatZ80Bus {
    fn new(code: &[u8]) -> Self {
        let mut ram = vec![0u8; 65536];
        ram[..code.len()].copy_from_slice(code);
        Self {
            ram,
            io_ports: [0; 256],
        }
    }
}

impl Z80Bus for FlatZ80Bus {
    fn read(&mut self, addr: u16) -> u8 {
        self.ram[usize::from(addr)]
    }
    fn write(&mut self, addr: u16, val: u8) {
        self.ram[usize::from(addr)] = val;
    }
    fn in_port(&mut self, port: u16) -> u8 {
        self.io_ports[(port & 0xFF) as usize]
    }
    fn out_port(&mut self, port: u16, val: u8) {
        self.io_ports[(port & 0xFF) as usize] = val;
    }
}

#[test]
fn zexdoc_8bit_alu_and_flags() {
    let mut bus = FlatZ80Bus::new(&[
        0x3E, 0x7F, // LD A, 0x7F
        0xC6, 0x01, // ADD A, 1 -> 0x80 (S=1, H=1, PV=1, C=0, N=0)
        0x3C, // INC A -> 0x81 (S=1, H=0, PV=0, C=0)
        0x3D, // DEC A -> 0x80 (PV=0, N=1)
        0x3D, // DEC A -> 0x7F (PV=1 overflow from 0x80->0x7F, H=1, N=1)
        0xE6, 0x0F, // AND 0x0F -> 0x0F (H=1, PV=1 even parity)
        0xEE, 0xFF, // XOR 0xFF -> 0xF0 (H=0, PV=1 even parity, S=1)
        0xF6, 0x01, // OR 0x01  -> 0xF1 (PV=0 odd parity)
        0xFE, 0xF1, // CP 0xF1  -> Z=1, N=1, A unchanged
    ]);
    let mut z80 = Z80::new();
    z80.reset();

    z80.step(&mut bus);
    z80.step(&mut bus); // ADD
    assert_eq!(z80.a, 0x80);
    assert_eq!(
        z80.f & (F_S | F_Z | F_H | F_PV | F_N | F_C),
        F_S | F_H | F_PV
    );

    z80.step(&mut bus); // INC
    assert_eq!(z80.a, 0x81);
    z80.step(&mut bus); // DEC -> 0x80
    z80.step(&mut bus); // DEC -> 0x7F (overflow)
    assert_eq!(z80.a, 0x7F);
    assert_ne!(z80.f & F_PV, 0);
    assert_ne!(z80.f & F_H, 0);

    z80.step(&mut bus); // AND
    assert_eq!(z80.a, 0x0F);
    assert_ne!(z80.f & F_H, 0);
    assert_ne!(z80.f & F_PV, 0);

    z80.step(&mut bus); // XOR
    assert_eq!(z80.a, 0xF0);
    assert_ne!(z80.f & F_PV, 0);

    z80.step(&mut bus); // OR
    assert_eq!(z80.a, 0xF1);
    assert_eq!(z80.f & F_PV, 0);

    z80.step(&mut bus); // CP
    assert_eq!(z80.a, 0xF1);
    assert_ne!(z80.f & F_Z, 0);
    assert_ne!(z80.f & F_N, 0);
}

#[test]
fn zexdoc_daa_exhaustive_valid_bcd_add_and_sub() {
    // Verify DAA across all 100 x 100 valid packed BCD pairs for ADD and SUB!
    let mut bus = FlatZ80Bus::new(&[
        0x80, // ADD A, B
        0x27, // DAA
        0x90, // SUB B
        0x27, // DAA
    ]);
    let mut z80 = Z80::new();
    for x in 0u8..100 {
        let bx = ((x / 10) << 4) | (x % 10);
        for y in 0u8..100 {
            let by = ((y / 10) << 4) | (y % 10);

            // BCD ADD
            z80.pc = 0;
            z80.a = bx;
            z80.b = by;
            z80.f = 0;
            z80.step(&mut bus);
            z80.step(&mut bus);
            let sum = x + y;
            let exp_bcd = (((sum % 100) / 10) << 4) | (sum % 10);
            assert_eq!(z80.a, exp_bcd, "BCD ADD {x} + {y}");
            assert_eq!((z80.f & F_C) != 0, sum >= 100, "BCD ADD carry {x} + {y}");

            // BCD SUB
            z80.pc = 2;
            z80.a = bx;
            z80.b = by;
            z80.f = 0;
            z80.step(&mut bus);
            z80.step(&mut bus);
            let diff = (x + 100 - y) % 100;
            let exp_sub = ((diff / 10) << 4) | (diff % 10);
            assert_eq!(z80.a, exp_sub, "BCD SUB {x} - {y}");
            assert_eq!((z80.f & F_C) != 0, x < y, "BCD SUB borrow {x} - {y}");
        }
    }
}

#[test]
fn zexdoc_rotates_shifts_cb_and_fdcb_iy_indexed() {
    let mut bus = FlatZ80Bus::new(&[
        0xFD, 0x21, 0x00, 0x30, // LD IY, 0x3000
        0xFD, 0x36, 0x05, 0x81, // LD (IY+5), 0x81
        0xFD, 0xCB, 0x05, 0x06, // RLC (IY+5) -> 0x03, C=1
        0xFD, 0xCB, 0x05, 0x1E, // RR (IY+5)  -> 0x81, C=1
        0xFD, 0xCB, 0x05, 0x2E, // SRA (IY+5) -> 0xC0, C=1
        0xFD, 0xCB, 0x05, 0x3E, // SRL (IY+5) -> 0x60, C=0
        0xFD, 0xCB, 0x05, 0xB6, // RES 6, (IY+5) -> 0x20
        0xFD, 0xCB, 0x05, 0xCE, // SET 1, (IY+5) -> 0x22
        0xFD, 0xCB, 0x05, 0x6E, // BIT 5, (IY+5) -> Z=0
    ]);
    let mut z80 = Z80::new();
    z80.reset();
    for _ in 0..9 {
        z80.step(&mut bus);
    }
    assert_eq!(bus.ram[0x3005], 0x22);
    assert_eq!(z80.f & F_Z, 0);
    assert_ne!(z80.f & F_H, 0);
}

#[test]
fn zexdoc_stack_call_ret_exx_ex_sp_hl_djnz_and_lddr_cpdr() {
    let mut bus = FlatZ80Bus::new(&[
        0x31, 0x00, 0x40, // 0x00: LD SP, 0x4000
        0x06, 0x04, // 0x03: LD B, 4
        0x3E, 0x00, // 0x05: LD A, 0
        0xC6, 0x03, // 0x07: ADD A, 3
        0x10, 0xFC, // 0x09: DJNZ -4 (to 0x07) -> A = 12
        0xCD, 0x20, 0x00, // 0x0B: CALL 0x0020
        0xD9, // 0x0E: EXX
        0x01, 0x34, 0x12, // 0x0F: LD BC, 0x1234 (shadow)
        0xD9, // 0x12: EXX (back to main)
        0xED, 0xB8, // 0x13: LDDR
        0x76, // 0x15: HALT
    ]);
    // Subroutine at 0x0020: PUSH HL; LD HL, 0x5555; EX (SP), HL; POP DE; RET
    bus.ram[0x0020..0x0027].copy_from_slice(&[
        0xE5, // PUSH HL
        0x21, 0x55, 0x55, // LD HL, 0x5555
        0xE3, // EX (SP), HL
        0xD1, // POP DE -> DE = 0x5555, HL restored!
        0xC9, // RET
    ]);
    // Source data for LDDR at 0x2000..=0x2002 -> copy backwards to 0x2100..=0x2102
    bus.ram[0x2000..0x2003].copy_from_slice(&[0xAA, 0xBB, 0xCC]);

    let mut z80 = Z80::new();
    z80.reset();
    z80.set_hl(0x2002);
    // Run up to CALL return, then prepare LDDR pointers before EXX/LDDR
    for _ in 0..16 {
        if z80.pc == 0x0E {
            break;
        }
        z80.step(&mut bus);
    }
    assert_eq!(z80.a, 12);
    assert_eq!(z80.de(), 0x5555);
    assert_eq!(z80.hl(), 0x2002);

    z80.set_de(0x2102);
    z80.set_bc(3);
    for _ in 0..12 {
        if z80.halted {
            break;
        }
        z80.step(&mut bus);
    }
    assert!(z80.halted);
    assert_eq!(&bus.ram[0x2100..0x2103], &[0xAA, 0xBB, 0xCC]);
    assert_eq!(z80.b_alt, 0x12);
    assert_eq!(z80.c_alt, 0x34);

    // Also verify CPDR (0xED 0xB9): search backwards through 0x2102..=0x2100 for 0xBB
    let mut cpdr_bus = FlatZ80Bus::new(&[
        0xED, 0xB9, // CPDR
        0x76, // HALT
    ]);
    cpdr_bus.ram[0x2100..0x2103].copy_from_slice(&[0xAA, 0xBB, 0xCC]);
    let mut z2 = Z80::new();
    z2.reset();
    z2.a = 0xBB;
    z2.set_hl(0x2102);
    z2.set_bc(3);
    for _ in 0..8 {
        if z2.halted {
            break;
        }
        z2.step(&mut cpdr_bus);
    }
    assert!(z2.halted);
    assert_ne!(z2.f & F_Z, 0, "CPDR must set Z when target byte matches");
    assert_eq!(
        z2.hl(),
        0x2100,
        "CPDR stops after matching 0x2101 and decrementing HL to 0x2100"
    );
    assert_eq!(z2.bc(), 1, "CPDR decremented BC twice (3 -> 2 -> 1)");
}

#[test]
fn zexdoc_ed_16bit_mem_loads_and_in_out_ports() {
    let mut bus = FlatZ80Bus::new(&[
        0x01, 0x10, 0x00, // LD BC, 0x0010 (port 0x10)
        0x3E, 0x5A, // LD A, 0x5A
        0xED, 0x79, // OUT (C), A
        0xED, 0x50, // IN D, (C) -> D = 0x5A
        0x16, 0x77, // LD D, 0x77 (DE = 0x7700)
        0xED, 0x53, 0x00, 0x50, // LD (0x5000), DE
        0xED, 0x4B, 0x00, 0x50, // LD BC, (0x5000)
    ]);
    let mut z80 = Z80::new();
    z80.reset();
    z80.step(&mut bus);
    z80.step(&mut bus);
    z80.step(&mut bus);
    assert_eq!(bus.io_ports[0x10], 0x5A);
    z80.step(&mut bus);
    assert_eq!(z80.d, 0x5A);
    z80.step(&mut bus);
    z80.step(&mut bus);
    z80.step(&mut bus);
    assert_eq!(z80.bc(), 0x7700);
}
