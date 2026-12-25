//! Motorola 68000 CCR flag masks, condition evaluation, and ALU flag helpers.

pub const FLAG_C: u16 = 0x0001;
pub const FLAG_V: u16 = 0x0002;
pub const FLAG_Z: u16 = 0x0004;
pub const FLAG_N: u16 = 0x0008;
pub const FLAG_X: u16 = 0x0010;
pub const FLAG_S: u16 = 0x2000;
pub const FLAG_T: u16 = 0x8000;
pub const SR_MASK: u16 = 0xA71F;

use super::Size;

#[inline]
pub fn eval_cond(cc: u8, sr: u16) -> bool {
    let c = (sr & FLAG_C) != 0;
    let v = (sr & FLAG_V) != 0;
    let z = (sr & FLAG_Z) != 0;
    let n = (sr & FLAG_N) != 0;
    match cc & 0x0F {
        0x0 => true,           // T
        0x1 => false,          // F
        0x2 => !c && !z,       // HI
        0x3 => c || z,         // LS
        0x4 => !c,             // CC / HS
        0x5 => c,              // CS / LO
        0x6 => !z,             // NE
        0x7 => z,              // EQ
        0x8 => !v,             // VC
        0x9 => v,              // VS
        0xA => !n,             // PL
        0xB => n,              // MI
        0xC => n == v,         // GE
        0xD => n != v,         // LT
        0xE => !z && (n == v), // GT
        0xF => z || (n != v),  // LE
        _ => unreachable!(),
    }
}

#[inline]
pub fn set_nz_clear_vc(sr: &mut u16, val: u32, size: Size) {
    let masked = val & size.mask();
    *sr &= !(FLAG_N | FLAG_Z | FLAG_V | FLAG_C);
    if masked == 0 {
        *sr |= FLAG_Z;
    }
    if (masked & size.msb()) != 0 {
        *sr |= FLAG_N;
    }
}

#[inline]
pub fn add_with_flags(sr: &mut u16, dst: u32, src: u32, size: Size) -> u32 {
    let mask = size.mask();
    let msb = size.msb();
    let a = dst & mask;
    let b = src & mask;
    let sum64 = u64::from(a) + u64::from(b);
    let res = (sum64 as u32) & mask;
    let carry = sum64 > u64::from(mask);
    let overflow = (!(a ^ b) & (a ^ res) & msb) != 0;

    *sr &= !(FLAG_X | FLAG_N | FLAG_Z | FLAG_V | FLAG_C);
    if (res & msb) != 0 {
        *sr |= FLAG_N;
    }
    if res == 0 {
        *sr |= FLAG_Z;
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
pub fn addx_with_flags(sr: &mut u16, dst: u32, src: u32, size: Size) -> u32 {
    let mask = size.mask();
    let msb = size.msb();
    let a = dst & mask;
    let b = src & mask;
    let x = u64::from((*sr & FLAG_X) != 0);
    let sum64 = u64::from(a) + u64::from(b) + x;
    let res = (sum64 as u32) & mask;
    let carry = sum64 > u64::from(mask);
    let overflow = (!(a ^ b) & (a ^ res) & msb) != 0;

    *sr &= !(FLAG_X | FLAG_N | FLAG_V | FLAG_C);
    if (res & msb) != 0 {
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
pub fn sub_with_flags(sr: &mut u16, dst: u32, src: u32, size: Size, update_x: bool) -> u32 {
    let mask = size.mask();
    let msb = size.msb();
    let a = dst & mask;
    let b = src & mask;
    let diff = a.wrapping_sub(b) & mask;
    let borrow = b > a;
    let overflow = ((a ^ b) & (a ^ diff) & msb) != 0;

    let clear_mask = if update_x {
        FLAG_X | FLAG_N | FLAG_Z | FLAG_V | FLAG_C
    } else {
        FLAG_N | FLAG_Z | FLAG_V | FLAG_C
    };
    *sr &= !clear_mask;
    if (diff & msb) != 0 {
        *sr |= FLAG_N;
    }
    if diff == 0 {
        *sr |= FLAG_Z;
    }
    if overflow {
        *sr |= FLAG_V;
    }
    if borrow {
        *sr |= FLAG_C;
        if update_x {
            *sr |= FLAG_X;
        }
    }
    diff
}

#[inline]
pub fn subx_with_flags(sr: &mut u16, dst: u32, src: u32, size: Size) -> u32 {
    let mask = size.mask();
    let msb = size.msb();
    let a = dst & mask;
    let b = src & mask;
    let x = u64::from((*sr & FLAG_X) != 0);
    let total_sub = u64::from(b) + x;
    let diff = (u64::from(a).wrapping_sub(total_sub) as u32) & mask;
    let borrow = total_sub > u64::from(a);
    let overflow = ((a ^ b) & (a ^ diff) & msb) != 0;

    *sr &= !(FLAG_X | FLAG_N | FLAG_V | FLAG_C);
    if (diff & msb) != 0 {
        *sr |= FLAG_N;
    }
    if diff != 0 {
        *sr &= !FLAG_Z;
    }
    if overflow {
        *sr |= FLAG_V;
    }
    if borrow {
        *sr |= FLAG_C | FLAG_X;
    }
    diff
}
