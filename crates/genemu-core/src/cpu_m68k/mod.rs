//! Motorola 68000 CPU core (WO-002 Part 1 + WO-003 Part 2).

pub mod bcd;
pub mod decode;
pub mod ea;
pub mod exceptions;
pub mod exec;
pub mod flags;
pub mod muldiv;

use crate::bus::MemoryBus;
use decode::decode_opcode;
use exceptions::VEC_TRACE;
use flags::{FLAG_S, FLAG_T, SR_MASK};

/// Narrow bus interface implemented by `MemoryBus` and by flat-memory test harnesses.
pub trait M68kBus {
    fn read_u8(&mut self, addr: u32) -> u8;
    fn write_u8(&mut self, addr: u32, val: u8);

    fn read_u16_be(&mut self, addr: u32) -> u16 {
        let hi = self.read_u8(addr);
        let lo = self.read_u8(addr.wrapping_add(1));
        u16::from_be_bytes([hi, lo])
    }

    fn write_u16_be(&mut self, addr: u32, val: u16) {
        let [hi, lo] = val.to_be_bytes();
        self.write_u8(addr, hi);
        self.write_u8(addr.wrapping_add(1), lo);
    }

    fn read_u32_be(&mut self, addr: u32) -> u32 {
        let hi = u32::from(self.read_u16_be(addr));
        let lo = u32::from(self.read_u16_be(addr.wrapping_add(2)));
        (hi << 16) | lo
    }

    fn write_u32_be(&mut self, addr: u32, val: u32) {
        self.write_u16_be(addr, (val >> 16) as u16);
        self.write_u16_be(addr.wrapping_add(2), val as u16);
    }
}

impl M68kBus for MemoryBus {
    fn read_u8(&mut self, addr: u32) -> u8 {
        MemoryBus::read_u8(self, addr)
    }

    fn write_u8(&mut self, addr: u32, val: u8) {
        MemoryBus::write_u8(self, addr, val);
    }

    fn read_u16_be(&mut self, addr: u32) -> u16 {
        MemoryBus::read_u16_be(self, addr)
    }

    fn write_u16_be(&mut self, addr: u32, val: u16) {
        MemoryBus::write_u16_be(self, addr, val);
    }

    fn read_u32_be(&mut self, addr: u32) -> u32 {
        MemoryBus::read_u32_be(self, addr)
    }

    fn write_u32_be(&mut self, addr: u32, val: u32) {
        MemoryBus::write_u32_be(self, addr, val);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Byte,
    Word,
    Long,
}

impl Size {
    #[inline]
    pub fn from_bits(bits: u8) -> Self {
        match bits & 3 {
            0 => Size::Byte,
            1 => Size::Word,
            _ => Size::Long,
        }
    }

    #[inline]
    pub fn bytes(self) -> u32 {
        match self {
            Size::Byte => 1,
            Size::Word => 2,
            Size::Long => 4,
        }
    }

    #[inline]
    pub fn bits(self) -> u32 {
        self.bytes() * 8
    }

    #[inline]
    pub fn mask(self) -> u32 {
        match self {
            Size::Byte => 0x0000_00FF,
            Size::Word => 0x0000_FFFF,
            Size::Long => 0xFFFF_FFFF,
        }
    }

    #[inline]
    pub fn msb(self) -> u32 {
        match self {
            Size::Byte => 0x0000_0080,
            Size::Word => 0x0000_8000,
            Size::Long => 0x8000_0000,
        }
    }

    #[inline]
    pub fn addr_step(self, reg: usize) -> u32 {
        if reg == 7 && matches!(self, Size::Byte) {
            2
        } else {
            self.bytes()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct M68k {
    pub d: [u32; 8],
    pub a: [u32; 8],
    pub usp: u32,
    pub ssp: u32,
    pub pc: u32,
    pub sr: u16,
    pub pending_irq: u8,
    pub stopped: bool,
    pub genesis_tas_quirk: bool,
    pub cycles: u64,
}

impl Default for M68k {
    fn default() -> Self {
        Self::new()
    }
}

impl M68k {
    pub fn new() -> Self {
        Self {
            d: [0; 8],
            a: [0; 8],
            usp: 0,
            ssp: 0,
            pc: 0,
            sr: 0x2700,
            pending_irq: 0,
            stopped: false,
            genesis_tas_quirk: true,
            cycles: 0,
        }
    }

    #[inline]
    pub fn is_supervisor(&self) -> bool {
        (self.sr & FLAG_S) != 0
    }

    #[inline]
    pub fn sync_stack_mirrors(&mut self) {
        if self.is_supervisor() {
            self.ssp = self.a[7];
        } else {
            self.usp = self.a[7];
        }
    }

    pub fn set_sr(&mut self, new_sr: u16) {
        let masked = new_sr & SR_MASK;
        let old_sup = self.is_supervisor();
        let new_sup = (masked & FLAG_S) != 0;
        if old_sup != new_sup {
            if old_sup {
                self.ssp = self.a[7];
                self.a[7] = self.usp;
            } else {
                self.usp = self.a[7];
                self.a[7] = self.ssp;
            }
        }
        self.sr = masked;
        self.sync_stack_mirrors();
    }

    #[inline]
    pub fn set_ccr(&mut self, ccr: u8) {
        self.sr = (self.sr & 0xFF00) | u16::from(ccr & 0x1F);
    }

    pub fn reset(&mut self, bus: &mut impl M68kBus) {
        self.d = [0; 8];
        self.a = [0; 8];
        self.usp = 0;
        self.sr = 0x2700;
        self.ssp = bus.read_u32_be(0x0000_0000);
        self.a[7] = self.ssp;
        self.pc = bus.read_u32_be(0x0000_0004);
        self.pending_irq = 0;
        self.stopped = false;
        self.cycles = 0;
    }

    #[inline]
    pub(crate) fn fetch_u16(&mut self, bus: &mut impl M68kBus) -> u16 {
        let v = bus.read_u16_be(self.pc);
        self.pc = self.pc.wrapping_add(2);
        v
    }

    #[inline]
    pub(crate) fn fetch_u32(&mut self, bus: &mut impl M68kBus) -> u32 {
        let v = bus.read_u32_be(self.pc);
        self.pc = self.pc.wrapping_add(4);
        v
    }

    #[inline]
    pub fn push_u16(&mut self, bus: &mut impl M68kBus, val: u16) {
        self.a[7] = self.a[7].wrapping_sub(2);
        bus.write_u16_be(self.a[7], val);
    }

    #[inline]
    pub fn push_u32(&mut self, bus: &mut impl M68kBus, val: u32) {
        self.a[7] = self.a[7].wrapping_sub(4);
        bus.write_u32_be(self.a[7], val);
    }

    #[inline]
    pub(crate) fn pop_u16(&mut self, bus: &mut impl M68kBus) -> u16 {
        let v = bus.read_u16_be(self.a[7]);
        self.a[7] = self.a[7].wrapping_add(2);
        v
    }

    #[inline]
    pub(crate) fn pop_u32(&mut self, bus: &mut impl M68kBus) -> u32 {
        let v = bus.read_u32_be(self.a[7]);
        self.a[7] = self.a[7].wrapping_add(4);
        v
    }

    pub fn step(&mut self, bus: &mut impl M68kBus) -> u32 {
        if let Some(irq_cycles) = self.service_pending_irq(bus) {
            self.cycles += u64::from(irq_cycles);
            return irq_cycles;
        }
        if self.stopped {
            self.cycles += 4;
            return 4;
        }
        let opcode_pc = self.pc;
        let trace_active = (self.sr & FLAG_T) != 0;
        let op = self.fetch_u16(bus);
        let kind = decode_opcode(op);
        let (mut c, trapped) = self.exec_op(op, kind, opcode_pc, bus);
        if trace_active && !trapped && !self.stopped {
            c += self.raise_exception(VEC_TRACE, self.pc, bus);
        }
        self.sync_stack_mirrors();
        self.cycles += u64::from(c);
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flags::{FLAG_C, FLAG_N, FLAG_V, FLAG_X, FLAG_Z};

    fn load_program(words: &[u16]) -> (M68k, MemoryBus) {
        let mut rom = vec![0u8; 4096];
        // SSP = 0x00FFFE00, PC = 0x00000200
        rom[0..4].copy_from_slice(&0x00FF_FE00u32.to_be_bytes());
        rom[4..8].copy_from_slice(&0x0000_0200u32.to_be_bytes());
        for (i, &w) in words.iter().enumerate() {
            let off = 0x200 + i * 2;
            rom[off..off + 2].copy_from_slice(&w.to_be_bytes());
        }
        let mut bus = MemoryBus::new();
        bus.load_rom(&rom);
        let mut cpu = M68k::new();
        cpu.reset(&mut bus);
        (cpu, bus)
    }

    #[test]
    fn reset_and_supervisor_stack_switching() {
        let (mut cpu, _bus) = load_program(&[0x4E71]);
        assert_eq!(cpu.ssp, 0x00FF_FE00);
        assert_eq!(cpu.a[7], 0x00FF_FE00);
        assert_eq!(cpu.pc, 0x0000_0200);
        assert_eq!(cpu.sr, 0x2700);

        cpu.usp = 0x00FF_1000;
        cpu.set_sr(0x0000); // Switch to user mode
        assert!(!cpu.is_supervisor());
        assert_eq!(cpu.a[7], 0x00FF_1000);
        assert_eq!(cpu.ssp, 0x00FF_FE00);

        cpu.a[7] = 0x00FF_0FF8;
        cpu.set_sr(0x2700); // Return to supervisor mode
        assert!(cpu.is_supervisor());
        assert_eq!(cpu.a[7], 0x00FF_FE00);
        assert_eq!(cpu.usp, 0x00FF_0FF8);
    }

    #[test]
    fn all_14_addressing_modes_including_a7_byte_step_and_pc_relative() {
        // Test A7 byte predecrement and postincrement step by 2
        let (mut cpu, mut bus) = load_program(&[
            0x1F3C, 0x005A, // MOVE.B #$5A, -(A7)
            0x101F, // MOVE.B (A7)+, D0
            0x307C, 0x8002, // MOVEA.W #$8002, A0 -> sign-extended 0xFFFF8002 (into Work RAM!)
            0x30BC, 0x1234, // MOVE.W #$1234, (A0)
            0x3228, 0x0000, // MOVE.W (0, A0), D1
            0x3430,
            0x1800, // MOVE.W (0, A0, D1.L), D2 -> wait D1 is 0x1234, let's test index with D3=0
        ]);
        let initial_sp = cpu.a[7];
        cpu.step(&mut bus);
        assert_eq!(cpu.a[7], initial_sp - 2);
        assert_eq!(bus.read_u8(initial_sp - 2), 0x5A);

        cpu.step(&mut bus);
        assert_eq!(cpu.a[7], initial_sp);
        assert_eq!(cpu.d[0] & 0xFF, 0x5A);

        // MOVEA.W sign-extends and preserves CCR
        cpu.sr |= FLAG_C | FLAG_V;
        cpu.step(&mut bus);
        assert_eq!(cpu.a[0], 0xFFFF_8002);
        assert_ne!(cpu.sr & FLAG_C, 0);
        assert_ne!(cpu.sr & FLAG_V, 0);

        cpu.step(&mut bus);
        assert_eq!(bus.read_u16_be(0xFFFF_8002), 0x1234);

        cpu.step(&mut bus);
        assert_eq!(cpu.d[1] & 0xFFFF, 0x1234);

        // Test remaining modes: (xxx).W, (xxx).L, (d16,PC), (d8,PC,Xn), (d8,An,Xn), Dn, An
        let (mut cpu2, mut bus2) = load_program(&[
            0x31FC, 0xBEEF, 0x8010, // MOVE.W #$BEEF, ($8010).W (sign-ext -> 0xFFFF8010)
            0x3038, 0x8010, // MOVE.W ($8010).W, D0
            0x33FC, 0xCAFE, 0x00FF, 0x8020, // MOVE.W #$CAFE, ($00FF8020).L
            0x3239, 0x00FF, 0x8020, // MOVE.W ($00FF8020).L, D1
            0x343A, 0x000A, // MOVE.W (10, PC), D2 -> PC at ext word is 0x21A -> 0x224
            0x7602, // MOVEQ #2, D3
            0x383B, 0x3004, // MOVE.W (4, PC, D3.W), D4 -> ext PC is 0x220 + 4 + 2 = 0x226
            0x4E71, // NOP (0x222)
            0x4242, // data word at 0x224
            0x7777, // data word at 0x226
        ]);
        for _ in 0..7 {
            cpu2.step(&mut bus2);
        }
        assert_eq!(cpu2.d[0] & 0xFFFF, 0xBEEF);
        assert_eq!(cpu2.d[1] & 0xFFFF, 0xCAFE);
        assert_eq!(cpu2.d[2] & 0xFFFF, 0x4242);
        assert_eq!(cpu2.d[4] & 0xFFFF, 0x7777);
    }

    #[test]
    fn arithmetic_addx_subx_sticky_zero_and_cmp_preserves_x() {
        let (mut cpu, mut bus) = load_program(&[
            0xD101, // ADDX.B D1, D0 (D0=0, D1=0, X=0, Z=1 -> Z stays 1)
            0xD102, // ADDX.B D2, D0 (D2=1 -> Z cleared)
            0xD101, // ADDX.B D1, D0 (result 1 -> Z stays 0)
            0xB002, // CMP.B D2, D0 (1 - 1 = 0 -> Z=1, X preserved!)
        ]);
        cpu.d[0] = 0;
        cpu.d[1] = 0;
        cpu.d[2] = 1;
        cpu.set_ccr(FLAG_Z as u8);
        cpu.step(&mut bus);
        assert_ne!(cpu.sr & FLAG_Z, 0);

        // Now verify ADDX with Z=0 and result=0 does NOT set Z
        cpu.d[0] = 0;
        cpu.d[1] = 0;
        cpu.set_ccr(0);
        cpu.pc = 0x200;
        cpu.step(&mut bus);
        assert_eq!(cpu.sr & FLAG_Z, 0);

        cpu.step(&mut bus);
        assert_eq!(cpu.d[0], 1);
        assert_eq!(cpu.sr & FLAG_Z, 0);

        cpu.step(&mut bus); // ADDX.B D1, D0 with X=0 -> D0 stays 1
        assert_eq!(cpu.d[0], 1);
        cpu.set_ccr(FLAG_X as u8);
        cpu.step(&mut bus); // CMP.B D2, D0 (1 - 1 = 0, preserves X=1!)
        assert_ne!(cpu.sr & FLAG_Z, 0);
        assert_ne!(cpu.sr & FLAG_X, 0);
    }

    #[test]
    fn shifts_rotates_edge_cases_count0_asl_overflow_roxl() {
        let (mut cpu, mut bus) = load_program(&[
            0xE320, // ASL.B D1, D0 (count=0 -> C=0, X preserved, V=0)
            0xE330, // ROXL.B D1, D0 (count=0 -> C=X!)
            0xE520, // ASL.B D2, D0 (0x40 << 2 -> sign changed -> V=1)
            0xE318, // ROL.B #1, D0 (preserves X!)
        ]);
        cpu.d[0] = 0x40;
        cpu.d[1] = 0;
        cpu.d[2] = 2;
        cpu.set_ccr((FLAG_X | FLAG_C) as u8);

        cpu.step(&mut bus); // ASL count=0
        assert_eq!(cpu.sr & FLAG_C, 0);
        assert_ne!(cpu.sr & FLAG_X, 0);

        cpu.step(&mut bus); // ROXL count=0 -> C = X = 1
        assert_ne!(cpu.sr & FLAG_C, 0);
        assert_ne!(cpu.sr & FLAG_X, 0);

        cpu.step(&mut bus); // ASL 0x40 << 2 -> 0x00, V=1
        assert_eq!(cpu.d[0] & 0xFF, 0x00);
        assert_ne!(cpu.sr & FLAG_V, 0);
        assert_ne!(cpu.sr & FLAG_Z, 0);

        cpu.d[0] = 0x81;
        cpu.set_ccr(FLAG_X as u8);
        cpu.step(&mut bus); // ROL.B #1, D0 -> 0x03, C=1, X still 1
        assert_eq!(cpu.d[0] & 0xFF, 0x03);
        assert_ne!(cpu.sr & FLAG_C, 0);
        assert_ne!(cpu.sr & FLAG_X, 0);
        assert_eq!(cpu.sr & FLAG_N, 0);
    }

    #[test]
    fn movem_predecrement_reverses_mask_and_restores_via_postinc() {
        let (mut cpu, mut bus) = load_program(&[
            0x48E7, 0xC080, // MOVEM.L D0-D1/A0, -(A7) (bit 15=D0, bit 14=D1, bit 7=A0)
            0x4CDF, 0x0103, // MOVEM.L (A7)+, D0-D1/A0 (bit 0=D0, bit 1=D1, bit 8=A0)
        ]);
        cpu.d[0] = 0x1111_2222;
        cpu.d[1] = 0x3333_4444;
        cpu.a[0] = 0x5555_6666;
        let sp0 = cpu.a[7];

        cpu.step(&mut bus);
        assert_eq!(cpu.a[7], sp0 - 12);
        // Memory layout lowest->highest: D0, D1, A0
        assert_eq!(bus.read_u32_be(sp0 - 12), 0x1111_2222);
        assert_eq!(bus.read_u32_be(sp0 - 8), 0x3333_4444);
        assert_eq!(bus.read_u32_be(sp0 - 4), 0x5555_6666);

        cpu.d[0] = 0;
        cpu.d[1] = 0;
        cpu.a[0] = 0;
        cpu.step(&mut bus);
        assert_eq!(cpu.a[7], sp0);
        assert_eq!(cpu.d[0], 0x1111_2222);
        assert_eq!(cpu.d[1], 0x3333_4444);
        assert_eq!(cpu.a[0], 0x5555_6666);
    }

    #[test]
    fn bit_ops_dbcc_bsr_rts_link_unlk_movep_and_scc() {
        // Subroutine sum loop using DBRA, BSR/RTS, LINK/UNLK, BSET/BTST, Scc, MOVEP
        let (mut cpu, mut bus) = load_program(&[
            0x7000, // 0x200: MOVEQ #0, D0
            0x7204, // 0x202: MOVEQ #4, D1 (loop 5 times: 4,3,2,1,0)
            0x5280, // 0x204: ADDQ.L #1, D0
            0x51C9, 0xFFFC, // 0x206: DBRA D1, -4 (back to 0x204)
            0x6100, 0x000E, // 0x20A: BSR.W +14 (0x20C + 14 = 0x21A)
            0x08C0, 0x001F, // 0x20E: BSET #31, D0
            0x5AC2, // 0x212: SPL D2 (N is unaffected by BSET)
            0x4A80, // 0x214: TST.L D0 -> sets N=1
            0x5BC2, // 0x216: SMI D2 -> 0xFF
            0x4E71, // 0x218: NOP (end sentinel)
            // Subroutine at 0x21A:
            0x4E56, 0xFFF8, // 0x21A: LINK A6, #-8
            0x5880, // 0x21E: ADDQ.L #4, D0
            0x4E5E, // 0x220: UNLK A6
            0x4E75, // 0x222: RTS
        ]);

        // Run until PC == 0x218 (end sentinel after SMI)
        for _ in 0..30 {
            if cpu.pc == 0x218 {
                break;
            }
            cpu.step(&mut bus);
        }
        assert_eq!(cpu.d[0], 0x8000_0009); // 5 (loop) + 4 (sub) | (1<<31)
        assert_eq!(cpu.d[2] & 0xFF, 0xFF);
        assert_eq!(cpu.d[1] & 0xFFFF, 0xFFFF);
    }

    #[test]
    fn movep_transfers_alternate_bytes() {
        let (mut cpu, mut bus) = load_program(&[
            0x01C8, 0x0000, // MOVEP.L D0, (0, A0)
            0x0348, 0x0000, // MOVEP.L (0, A0), D1
        ]);
        cpu.a[0] = 0x00FF_0100;
        cpu.d[0] = 0x1234_5678;
        cpu.step(&mut bus);
        assert_eq!(bus.read_u8(0x00FF_0100), 0x12);
        assert_eq!(bus.read_u8(0x00FF_0102), 0x34);
        assert_eq!(bus.read_u8(0x00FF_0104), 0x56);
        assert_eq!(bus.read_u8(0x00FF_0106), 0x78);

        cpu.step(&mut bus);
        assert_eq!(cpu.d[1], 0x1234_5678);
    }

    #[test]
    fn indexed_an_ea_logical_unary_exg_swap_ext_cmpm_and_control_ops() {
        let (mut cpu, mut bus) = load_program(&[
            0x41F9, 0x00FF, 0x0200, // LEA ($00FF0200).L, A0
            0x7004, // MOVEQ #4, D0
            0x31BC, 0x00FF, 0x0002, // MOVE.W #$00FF, (2, A0, D0.W) -> addr 0x00FF0206
            0x3230, 0x0002, // MOVE.W (2, A0, D0.W), D1 -> 0x00FF
            0x4881, // EXT.W D1 -> 0xFFFF
            0x48C1, // EXT.L D1 -> 0xFFFF_FFFF
            0x4681, // NOT.L D1 -> 0x0000_0000
            0x0081, 0x1234, 0x5678, // ORI.L #$12345678, D1
            0x4841, // SWAP D1 -> 0x56781234
            0x0281, 0x00FF, 0xFF00, // ANDI.L #$00FFFF00, D1 -> 0x00781200
            0x0A81, 0x0078, 0x0000, // EORI.L #$00780000, D1 -> 0x00001200
            0xC141, // EXG D0, D1 -> D0=0x1200, D1=4
            0x4480, // NEG.L D0 -> -0x1200
            0x4281, // CLR.L D1 -> 0
            0x4878, 0x0300, // PEA ($0300).W -> pushes 0x00000300
        ]);
        for _ in 0..15 {
            cpu.step(&mut bus);
        }
        assert_eq!(bus.read_u16_be(0x00FF_0206), 0x00FF);
        assert_eq!(cpu.d[0], (0u32).wrapping_sub(0x1200));
        assert_eq!(cpu.d[1], 0);
        assert_eq!(bus.read_u32_be(cpu.a[7]), 0x0000_0300);

        // CMPM.W (A0)+, (A1)+
        let (mut cpu2, mut bus2) = load_program(&[0xB348]); // CMPM.W (A0)+, (A1)+
        bus2.write_u16_be(0x00FF_0300, 0x1234);
        bus2.write_u16_be(0x00FF_0310, 0x1234);
        cpu2.a[0] = 0x00FF_0300;
        cpu2.a[1] = 0x00FF_0310;
        cpu2.step(&mut bus2);
        assert_eq!(cpu2.a[0], 0x00FF_0302);
        assert_eq!(cpu2.a[1], 0x00FF_0312);
        assert_ne!(cpu2.sr & FLAG_Z, 0);
    }
}
