//! Motorola 68000 multiply and divide instructions: MULU, MULS, DIVU, DIVS.

use super::flags::{set_nz_clear_vc, FLAG_C, FLAG_N, FLAG_V, FLAG_Z};
use super::{M68k, M68kBus, Size};

impl M68k {
    pub(crate) fn exec_mulu(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let dreg = ((op >> 9) & 7) as usize;
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, Size::Word);
        let src = self.read_loc(bus, loc, Size::Word) & 0xFFFF;
        let dst = self.d[dreg] & 0xFFFF;
        let res = dst * src;
        self.d[dreg] = res;
        set_nz_clear_vc(&mut self.sr, res, Size::Long);
        let ones = src.count_ones();
        38 + 2 * ones + Self::ea_cycles(mode, reg, Size::Word)
    }

    pub(crate) fn exec_muls(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let dreg = ((op >> 9) & 7) as usize;
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, Size::Word);
        let src_u16 = self.read_loc(bus, loc, Size::Word) as u16;
        let src = i32::from(src_u16 as i16);
        let dst = i32::from((self.d[dreg] as u16) as i16);
        let res = (dst * src) as u32;
        self.d[dreg] = res;
        set_nz_clear_vc(&mut self.sr, res, Size::Long);
        let transitions = ((u32::from(src_u16) << 1) ^ u32::from(src_u16)).count_ones();
        38 + 2 * transitions + Self::ea_cycles(mode, reg, Size::Word)
    }

    /// Returns `(cycles, trapped)`.
    pub(crate) fn exec_divu(&mut self, op: u16, bus: &mut impl M68kBus) -> (u32, bool) {
        let dreg = ((op >> 9) & 7) as usize;
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, Size::Word);
        let divisor = self.read_loc(bus, loc, Size::Word) & 0xFFFF;
        let ea_c = Self::ea_cycles(mode, reg, Size::Word);

        if divisor == 0 {
            self.sr &= !(FLAG_N | FLAG_Z | FLAG_V | FLAG_C);
            let exc_c = self.raise_exception(5, self.pc, bus);
            return (exc_c + ea_c, true);
        }

        let dividend = self.d[dreg];
        let quotient = dividend / divisor;
        let remainder = dividend % divisor;

        if quotient > 0xFFFF {
            self.sr &= !FLAG_C;
            self.sr |= FLAG_V;
            return (76 + ea_c, false);
        }

        self.d[dreg] = (remainder << 16) | (quotient & 0xFFFF);
        set_nz_clear_vc(&mut self.sr, quotient, Size::Word);
        (140 + ea_c, false)
    }

    /// Returns `(cycles, trapped)`.
    pub(crate) fn exec_divs(&mut self, op: u16, bus: &mut impl M68kBus) -> (u32, bool) {
        let dreg = ((op >> 9) & 7) as usize;
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, Size::Word);
        let divisor = i64::from((self.read_loc(bus, loc, Size::Word) as u16) as i16);
        let ea_c = Self::ea_cycles(mode, reg, Size::Word);

        if divisor == 0 {
            self.sr &= !(FLAG_N | FLAG_Z | FLAG_V | FLAG_C);
            let exc_c = self.raise_exception(5, self.pc, bus);
            return (exc_c + ea_c, true);
        }

        let dividend = i64::from(self.d[dreg] as i32);
        let quotient = dividend / divisor;
        let remainder = dividend % divisor;

        if !(-32768..=32767).contains(&quotient) {
            self.sr &= !FLAG_C;
            self.sr |= FLAG_V;
            return (120 + ea_c, false);
        }

        let q16 = (quotient as i16) as u16;
        let r16 = (remainder as i16) as u16;
        self.d[dreg] = (u32::from(r16) << 16) | u32::from(q16);
        set_nz_clear_vc(&mut self.sr, u32::from(q16), Size::Word);
        (158 + ea_c, false)
    }
}
