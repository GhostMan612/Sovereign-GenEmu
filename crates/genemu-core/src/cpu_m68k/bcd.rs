//! Motorola 68000 BCD instructions: ABCD, SBCD, NBCD with silicon-accurate flags.

use super::ea::EaLocation;
use super::flags::{FLAG_C, FLAG_N, FLAG_V, FLAG_X, FLAG_Z};
use super::{M68k, M68kBus, Size};

#[inline]
pub(crate) fn bcd_add(sr: &mut u16, dst: u8, src: u8) -> u8 {
    let x = u16::from((*sr & FLAG_X) != 0);
    let unadjusted = u16::from(dst) + u16::from(src) + x;
    let low_carry = (dst & 0x0F) + (src & 0x0F) + (x as u8) > 0x09;
    let mut adjust: u16 = if low_carry { 0x06 } else { 0x00 };
    let carry = (unadjusted + adjust) > 0x9F;
    if carry {
        adjust += 0x60;
    }
    let res = ((unadjusted + adjust) & 0xFF) as u8;
    let overflow = (!(unadjusted as u8) & res & 0x80) != 0;

    *sr &= !(FLAG_X | FLAG_N | FLAG_V | FLAG_C);
    if (res & 0x80) != 0 {
        *sr |= FLAG_N;
    }
    if res != 0 {
        *sr &= !FLAG_Z;
    }
    if overflow {
        *sr |= FLAG_V;
    }
    if carry {
        *sr |= FLAG_C | FLAG_X;
    }
    res
}

#[inline]
pub(crate) fn bcd_sub(sr: &mut u16, dst: u8, src: u8) -> u8 {
    let x = u8::from((*sr & FLAG_X) != 0);
    let unadjusted = i16::from(dst) - i16::from(src) - i16::from(x);
    let low_borrow = (dst & 0x0F) < ((src & 0x0F) + x);
    let mut res_i16 = unadjusted;
    if low_borrow {
        res_i16 -= 0x06;
    }
    let borrow = unadjusted < 0 || res_i16 < 0;
    if borrow {
        res_i16 -= 0x60;
    }
    let res = (res_i16 & 0xFF) as u8;
    let overflow = ((unadjusted as u8) & !res & 0x80) != 0;

    *sr &= !(FLAG_X | FLAG_N | FLAG_V | FLAG_C);
    if (res & 0x80) != 0 {
        *sr |= FLAG_N;
    }
    if res != 0 {
        *sr &= !FLAG_Z;
    }
    if overflow {
        *sr |= FLAG_V;
    }
    if borrow {
        *sr |= FLAG_C | FLAG_X;
    }
    res
}

impl M68k {
    pub(crate) fn exec_abcd_sbcd(&mut self, op: u16, bus: &mut impl M68kBus, is_add: bool) -> u32 {
        let rx = ((op >> 9) & 7) as u8;
        let ry = (op & 7) as u8;
        let is_mem = (op & 0x0008) != 0;

        if is_mem {
            let src_loc = self.resolve_ea(bus, 4, ry, Size::Byte);
            let src = self.read_loc(bus, src_loc, Size::Byte) as u8;
            let dst_loc = self.resolve_ea(bus, 4, rx, Size::Byte);
            let dst = self.read_loc(bus, dst_loc, Size::Byte) as u8;
            let res = if is_add {
                bcd_add(&mut self.sr, dst, src)
            } else {
                bcd_sub(&mut self.sr, dst, src)
            };
            self.write_loc(bus, dst_loc, Size::Byte, u32::from(res));
            18
        } else {
            let src = (self.d[ry as usize] & 0xFF) as u8;
            let dst = (self.d[rx as usize] & 0xFF) as u8;
            let res = if is_add {
                bcd_add(&mut self.sr, dst, src)
            } else {
                bcd_sub(&mut self.sr, dst, src)
            };
            self.write_loc(
                bus,
                EaLocation::DataReg(rx as usize),
                Size::Byte,
                u32::from(res),
            );
            6
        }
    }

    pub(crate) fn exec_nbcd(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, Size::Byte);
        let src = self.read_loc(bus, loc, Size::Byte) as u8;
        let res = bcd_sub(&mut self.sr, 0, src);
        self.write_loc(bus, loc, Size::Byte, u32::from(res));
        (if mode == 0 { 6 } else { 8 }) + Self::ea_cycles(mode, reg, Size::Byte)
    }
}
