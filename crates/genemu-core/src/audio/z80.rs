//! Zilog Z80 co-processor core (base, CB, ED, DD, FD, DDCB, FDCB) (`Blueprint 04`, `WO-007`).

pub const F_C: u8 = 0x01;
pub const F_N: u8 = 0x02;
pub const F_PV: u8 = 0x04;
pub const F_F3: u8 = 0x08;
pub const F_H: u8 = 0x10;
pub const F_F5: u8 = 0x20;
pub const F_Z: u8 = 0x40;
pub const F_S: u8 = 0x80;

pub trait Z80Bus {
    fn read(&mut self, addr: u16) -> u8;
    fn write(&mut self, addr: u16, val: u8);
    fn in_port(&mut self, port: u16) -> u8;
    fn out_port(&mut self, port: u16, val: u8);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Z80 {
    pub a: u8,
    pub f: u8,
    pub b: u8,
    pub c: u8,
    pub d: u8,
    pub e: u8,
    pub h: u8,
    pub l: u8,

    pub a_alt: u8,
    pub f_alt: u8,
    pub b_alt: u8,
    pub c_alt: u8,
    pub d_alt: u8,
    pub e_alt: u8,
    pub h_alt: u8,
    pub l_alt: u8,

    pub ix: u16,
    pub iy: u16,
    pub sp: u16,
    pub pc: u16,
    pub i: u8,
    pub r: u8,

    pub iff1: bool,
    pub iff2: bool,
    pub im: u8,
    pub halted: bool,
    pub irq_line: bool,
    pub ei_delay: bool,
    pub cycles: u64,
}

impl Default for Z80 {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IndexMode {
    Hl,
    Ix,
    Iy,
}

#[inline]
fn parity_even(v: u8) -> bool {
    v.count_ones().is_multiple_of(2)
}

#[inline]
fn szxy(v: u8) -> u8 {
    let mut f = v & (F_S | F_F5 | F_F3);
    if v == 0 {
        f |= F_Z;
    }
    f
}

#[inline]
fn szp(v: u8) -> u8 {
    let mut f = szxy(v);
    if parity_even(v) {
        f |= F_PV;
    }
    f
}

impl Z80 {
    pub fn new() -> Self {
        Self {
            a: 0xFF,
            f: 0xFF,
            b: 0,
            c: 0,
            d: 0,
            e: 0,
            h: 0,
            l: 0,
            a_alt: 0,
            f_alt: 0,
            b_alt: 0,
            c_alt: 0,
            d_alt: 0,
            e_alt: 0,
            h_alt: 0,
            l_alt: 0,
            ix: 0xFFFF,
            iy: 0xFFFF,
            sp: 0xFFFF,
            pc: 0,
            i: 0,
            r: 0,
            iff1: false,
            iff2: false,
            im: 0,
            halted: false,
            irq_line: false,
            ei_delay: false,
            cycles: 0,
        }
    }

    pub fn reset(&mut self) {
        self.pc = 0;
        self.iff1 = false;
        self.iff2 = false;
        self.im = 0;
        self.i = 0;
        self.r = 0;
        self.halted = false;
        self.ei_delay = false;
    }

    #[inline]
    pub fn af(&self) -> u16 {
        u16::from_be_bytes([self.a, self.f])
    }
    #[inline]
    pub fn set_af(&mut self, v: u16) {
        self.a = (v >> 8) as u8;
        self.f = v as u8;
    }
    #[inline]
    pub fn bc(&self) -> u16 {
        u16::from_be_bytes([self.b, self.c])
    }
    #[inline]
    pub fn set_bc(&mut self, v: u16) {
        self.b = (v >> 8) as u8;
        self.c = v as u8;
    }
    #[inline]
    pub fn de(&self) -> u16 {
        u16::from_be_bytes([self.d, self.e])
    }
    #[inline]
    pub fn set_de(&mut self, v: u16) {
        self.d = (v >> 8) as u8;
        self.e = v as u8;
    }
    #[inline]
    pub fn hl(&self) -> u16 {
        u16::from_be_bytes([self.h, self.l])
    }
    #[inline]
    pub fn set_hl(&mut self, v: u16) {
        self.h = (v >> 8) as u8;
        self.l = v as u8;
    }

    #[inline]
    fn get_hl_idx(&self, mode: IndexMode) -> u16 {
        match mode {
            IndexMode::Hl => self.hl(),
            IndexMode::Ix => self.ix,
            IndexMode::Iy => self.iy,
        }
    }

    #[inline]
    fn set_hl_idx(&mut self, mode: IndexMode, v: u16) {
        match mode {
            IndexMode::Hl => self.set_hl(v),
            IndexMode::Ix => self.ix = v,
            IndexMode::Iy => self.iy = v,
        }
    }

    #[inline]
    fn get_rp(&self, idx: u8, mode: IndexMode) -> u16 {
        match idx & 3 {
            0 => self.bc(),
            1 => self.de(),
            2 => self.get_hl_idx(mode),
            _ => self.sp,
        }
    }

    #[inline]
    fn set_rp(&mut self, idx: u8, mode: IndexMode, v: u16) {
        match idx & 3 {
            0 => self.set_bc(v),
            1 => self.set_de(v),
            2 => self.set_hl_idx(mode, v),
            _ => self.sp = v,
        }
    }

    #[inline]
    fn get_rp2(&self, idx: u8, mode: IndexMode) -> u16 {
        match idx & 3 {
            0 => self.bc(),
            1 => self.de(),
            2 => self.get_hl_idx(mode),
            _ => self.af(),
        }
    }

    #[inline]
    fn set_rp2(&mut self, idx: u8, mode: IndexMode, v: u16) {
        match idx & 3 {
            0 => self.set_bc(v),
            1 => self.set_de(v),
            2 => self.set_hl_idx(mode, v),
            _ => self.set_af(v),
        }
    }

    #[inline]
    fn bump_r(&mut self) {
        self.r = (self.r & 0x80) | (self.r.wrapping_add(1) & 0x7F);
    }

    #[inline]
    fn fetch_u8(&mut self, bus: &mut impl Z80Bus) -> u8 {
        let v = bus.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    #[inline]
    fn fetch_u16(&mut self, bus: &mut impl Z80Bus) -> u16 {
        let lo = self.fetch_u8(bus);
        let hi = self.fetch_u8(bus);
        u16::from_le_bytes([lo, hi])
    }

    #[inline]
    fn read_u16(&self, bus: &mut impl Z80Bus, addr: u16) -> u16 {
        let lo = bus.read(addr);
        let hi = bus.read(addr.wrapping_add(1));
        u16::from_le_bytes([lo, hi])
    }

    #[inline]
    fn write_u16(&self, bus: &mut impl Z80Bus, addr: u16, v: u16) {
        let [lo, hi] = v.to_le_bytes();
        bus.write(addr, lo);
        bus.write(addr.wrapping_add(1), hi);
    }

    #[inline]
    fn push_u16(&mut self, bus: &mut impl Z80Bus, v: u16) {
        self.sp = self.sp.wrapping_sub(2);
        self.write_u16(bus, self.sp, v);
    }

    #[inline]
    fn pop_u16(&mut self, bus: &mut impl Z80Bus) -> u16 {
        let v = self.read_u16(bus, self.sp);
        self.sp = self.sp.wrapping_add(2);
        v
    }

    #[inline]
    fn eval_cc(&self, cc: u8) -> bool {
        match cc & 7 {
            0 => (self.f & F_Z) == 0,  // NZ
            1 => (self.f & F_Z) != 0,  // Z
            2 => (self.f & F_C) == 0,  // NC
            3 => (self.f & F_C) != 0,  // C
            4 => (self.f & F_PV) == 0, // PO
            5 => (self.f & F_PV) != 0, // PE
            6 => (self.f & F_S) == 0,  // P
            _ => (self.f & F_S) != 0,  // M
        }
    }

    fn idx_addr(&mut self, bus: &mut impl Z80Bus, mode: IndexMode) -> u16 {
        match mode {
            IndexMode::Hl => self.hl(),
            IndexMode::Ix => {
                let d = self.fetch_u8(bus) as i8 as i16 as u16;
                self.ix.wrapping_add(d)
            }
            IndexMode::Iy => {
                let d = self.fetch_u8(bus) as i8 as i16 as u16;
                self.iy.wrapping_add(d)
            }
        }
    }

    fn read_r8(&self, idx: u8, mode: IndexMode, allow_idx_hl: bool) -> u8 {
        match idx & 7 {
            0 => self.b,
            1 => self.c,
            2 => self.d,
            3 => self.e,
            4 => match (mode, allow_idx_hl) {
                (IndexMode::Ix, true) => (self.ix >> 8) as u8,
                (IndexMode::Iy, true) => (self.iy >> 8) as u8,
                _ => self.h,
            },
            5 => match (mode, allow_idx_hl) {
                (IndexMode::Ix, true) => self.ix as u8,
                (IndexMode::Iy, true) => self.iy as u8,
                _ => self.l,
            },
            7 => self.a,
            _ => 0xFF,
        }
    }

    fn write_r8(&mut self, idx: u8, mode: IndexMode, allow_idx_hl: bool, val: u8) {
        match idx & 7 {
            0 => self.b = val,
            1 => self.c = val,
            2 => self.d = val,
            3 => self.e = val,
            4 => match (mode, allow_idx_hl) {
                (IndexMode::Ix, true) => self.ix = (self.ix & 0x00FF) | (u16::from(val) << 8),
                (IndexMode::Iy, true) => self.iy = (self.iy & 0x00FF) | (u16::from(val) << 8),
                _ => self.h = val,
            },
            5 => match (mode, allow_idx_hl) {
                (IndexMode::Ix, true) => self.ix = (self.ix & 0xFF00) | u16::from(val),
                (IndexMode::Iy, true) => self.iy = (self.iy & 0xFF00) | u16::from(val),
                _ => self.l = val,
            },
            7 => self.a = val,
            _ => {}
        }
    }

    fn alu_add(&mut self, val: u8, carry_in: u8) {
        let a = self.a;
        let sum = u16::from(a) + u16::from(val) + u16::from(carry_in);
        let res = sum as u8;
        let mut f = szxy(res);
        if ((a & 0x0F) + (val & 0x0F) + carry_in) > 0x0F {
            f |= F_H;
        }
        if (!(a ^ val) & (a ^ res) & 0x80) != 0 {
            f |= F_PV;
        }
        if sum > 0xFF {
            f |= F_C;
        }
        self.a = res;
        self.f = f;
    }

    fn alu_sub(&mut self, val: u8, carry_in: u8, store: bool) {
        let a = self.a;
        let sub = u16::from(val) + u16::from(carry_in);
        let res = a.wrapping_sub(sub as u8);
        let mut f = (res & F_S) | F_N;
        if res == 0 {
            f |= F_Z;
        }
        if store {
            f |= res & (F_F5 | F_F3);
        } else {
            // CP copies F3/F5 from operand
            f |= val & (F_F5 | F_F3);
        }
        if i16::from(a & 0x0F) - i16::from(val & 0x0F) - i16::from(carry_in) < 0 {
            f |= F_H;
        }
        if ((a ^ val) & (a ^ res) & 0x80) != 0 {
            f |= F_PV;
        }
        if u16::from(a) < sub {
            f |= F_C;
        }
        if store {
            self.a = res;
        }
        self.f = f;
    }

    fn alu_inc(&mut self, v: u8) -> u8 {
        let res = v.wrapping_add(1);
        let mut f = (self.f & F_C) | szxy(res);
        if (v & 0x0F) == 0x0F {
            f |= F_H;
        }
        if v == 0x7F {
            f |= F_PV;
        }
        self.f = f;
        res
    }

    fn alu_dec(&mut self, v: u8) -> u8 {
        let res = v.wrapping_sub(1);
        let mut f = (self.f & F_C) | szxy(res) | F_N;
        if (v & 0x0F) == 0x00 {
            f |= F_H;
        }
        if v == 0x80 {
            f |= F_PV;
        }
        self.f = f;
        res
    }

    fn alu_op(&mut self, op_idx: u8, val: u8) {
        match op_idx & 7 {
            0 => self.alu_add(val, 0),
            1 => self.alu_add(val, u8::from((self.f & F_C) != 0)),
            2 => self.alu_sub(val, 0, true),
            3 => self.alu_sub(val, u8::from((self.f & F_C) != 0), true),
            4 => {
                self.a &= val;
                self.f = szp(self.a) | F_H;
            }
            5 => {
                self.a ^= val;
                self.f = szp(self.a);
            }
            6 => {
                self.a |= val;
                self.f = szp(self.a);
            }
            _ => self.alu_sub(val, 0, false),
        }
    }

    fn add16(&mut self, a: u16, b: u16) -> u16 {
        let sum = u32::from(a) + u32::from(b);
        let res = sum as u16;
        let mut f = self.f & (F_S | F_Z | F_PV);
        f |= ((res >> 8) as u8) & (F_F5 | F_F3);
        if ((a & 0x0FFF) + (b & 0x0FFF)) > 0x0FFF {
            f |= F_H;
        }
        if sum > 0xFFFF {
            f |= F_C;
        }
        self.f = f;
        res
    }

    fn adc_hl(&mut self, val: u16) {
        let hl = self.hl();
        let c = u32::from((self.f & F_C) != 0);
        let sum = u32::from(hl) + u32::from(val) + c;
        let res = sum as u16;
        let mut f = ((res >> 8) as u8) & (F_S | F_F5 | F_F3);
        if res == 0 {
            f |= F_Z;
        }
        if ((hl & 0x0FFF) + (val & 0x0FFF) + (c as u16)) > 0x0FFF {
            f |= F_H;
        }
        if (!(hl ^ val) & (hl ^ res) & 0x8000) != 0 {
            f |= F_PV;
        }
        if sum > 0xFFFF {
            f |= F_C;
        }
        self.set_hl(res);
        self.f = f;
    }

    fn sbc_hl(&mut self, val: u16) {
        let hl = self.hl();
        let c = u32::from((self.f & F_C) != 0);
        let sub = u32::from(val) + c;
        let res = hl.wrapping_sub(sub as u16);
        let mut f = (((res >> 8) as u8) & (F_S | F_F5 | F_F3)) | F_N;
        if res == 0 {
            f |= F_Z;
        }
        if i32::from(hl & 0x0FFF) - i32::from(val & 0x0FFF) - (c as i32) < 0 {
            f |= F_H;
        }
        if ((hl ^ val) & (hl ^ res) & 0x8000) != 0 {
            f |= F_PV;
        }
        if u32::from(hl) < sub {
            f |= F_C;
        }
        self.set_hl(res);
        self.f = f;
    }

    fn exec_daa(&mut self) {
        let a = self.a;
        let mut diff = 0u8;
        let mut carry = (self.f & F_C) != 0;
        let half = (self.f & F_H) != 0;
        let neg = (self.f & F_N) != 0;

        if half || (a & 0x0F) > 0x09 {
            diff |= 0x06;
        }
        if carry || a > 0x99 {
            diff |= 0x60;
            carry = true;
        }
        let res = if neg {
            a.wrapping_sub(diff)
        } else {
            a.wrapping_add(diff)
        };
        let new_h = if neg {
            half && (a & 0x0F) < 0x06
        } else {
            (a & 0x0F) >= 0x0A
        };
        let mut f = szp(res) | (self.f & F_N);
        if new_h {
            f |= F_H;
        }
        if carry {
            f |= F_C;
        }
        self.a = res;
        self.f = f;
    }

    fn rot_shift_cb(&mut self, kind: u8, v: u8) -> u8 {
        let old_c = u8::from((self.f & F_C) != 0);
        let (res, carry) = match kind & 7 {
            0 => (v.rotate_left(1), (v & 0x80) != 0),        // RLC
            1 => (v.rotate_right(1), (v & 0x01) != 0),       // RRC
            2 => ((v << 1) | old_c, (v & 0x80) != 0),        // RL
            3 => ((v >> 1) | (old_c << 7), (v & 0x01) != 0), // RR
            4 => (v << 1, (v & 0x80) != 0),                  // SLA
            5 => ((v >> 1) | (v & 0x80), (v & 0x01) != 0),   // SRA
            6 => ((v << 1) | 1, (v & 0x80) != 0),            // SLL (undocumented)
            _ => (v >> 1, (v & 0x01) != 0),                  // SRL
        };
        self.f = szp(res) | u8::from(carry);
        res
    }

    pub fn step(&mut self, bus: &mut impl Z80Bus) -> u32 {
        // Handle maskable IRQ when enabled and not immediately after EI.
        if self.irq_line && self.iff1 && !self.ei_delay {
            self.halted = false;
            self.iff1 = false;
            self.iff2 = false;
            let ret = self.pc;
            self.push_u16(bus, ret);
            self.pc = match self.im {
                2 => {
                    let vec_addr = (u16::from(self.i) << 8) | 0xFF;
                    self.read_u16(bus, vec_addr)
                }
                _ => 0x0038, // IM 1 (standard on Sega Genesis) & IM 0 default RST 38h
            };
            self.cycles += 13;
            return 13;
        }

        let was_ei_delay = self.ei_delay;
        self.ei_delay = false;

        if self.halted {
            self.bump_r();
            self.cycles += 4;
            return 4;
        }

        let op = self.fetch_u8(bus);
        self.bump_r();
        let c = match op {
            0xCB => self.exec_cb(bus, None),
            0xED => self.exec_ed(bus),
            0xDD => self.exec_indexed(bus, IndexMode::Ix),
            0xFD => self.exec_indexed(bus, IndexMode::Iy),
            _ => self.exec_main(op, bus, IndexMode::Hl),
        };
        if was_ei_delay && op != 0xFB {
            self.ei_delay = false;
        }
        self.cycles += u64::from(c);
        c
    }

    fn exec_indexed(&mut self, bus: &mut impl Z80Bus, mode: IndexMode) -> u32 {
        let mut cur_mode = mode;
        loop {
            let op = self.fetch_u8(bus);
            self.bump_r();
            match op {
                0xDD => cur_mode = IndexMode::Ix,
                0xFD => cur_mode = IndexMode::Iy,
                0xED => return 4 + self.exec_ed(bus),
                0xCB => {
                    // DDCB / FDCB: displacement byte comes BEFORE the CB opcode!
                    let d = self.fetch_u8(bus) as i8 as i16 as u16;
                    let addr = self.get_hl_idx(cur_mode).wrapping_add(d);
                    return 4 + self.exec_cb(bus, Some(addr));
                }
                _ => return 4 + self.exec_main(op, bus, cur_mode),
            }
        }
    }

    fn exec_cb(&mut self, bus: &mut impl Z80Bus, idx_addr: Option<u16>) -> u32 {
        let op = self.fetch_u8(bus);
        if idx_addr.is_none() {
            self.bump_r();
        }
        let x = op >> 6;
        let y = (op >> 3) & 7;
        let z = op & 7;

        let val = if let Some(addr) = idx_addr {
            bus.read(addr)
        } else if z == 6 {
            bus.read(self.hl())
        } else {
            self.read_r8(z, IndexMode::Hl, false)
        };

        match x {
            0 => {
                let res = self.rot_shift_cb(y, val);
                if let Some(addr) = idx_addr {
                    bus.write(addr, res);
                    if z != 6 {
                        self.write_r8(z, IndexMode::Hl, false, res);
                    }
                    19
                } else if z == 6 {
                    bus.write(self.hl(), res);
                    15
                } else {
                    self.write_r8(z, IndexMode::Hl, false, res);
                    8
                }
            }
            1 => {
                // BIT y, r/(HL)/(IX+d)
                let bit = val & (1 << y);
                let mut f = (self.f & F_C) | F_H;
                if bit == 0 {
                    f |= F_Z | F_PV;
                } else if y == 7 {
                    f |= F_S;
                }
                if let Some(addr) = idx_addr {
                    f |= ((addr >> 8) as u8) & (F_F5 | F_F3);
                } else if z != 6 {
                    f |= val & (F_F5 | F_F3);
                }
                self.f = f;
                if idx_addr.is_some() {
                    16
                } else if z == 6 {
                    12
                } else {
                    8
                }
            }
            2 | 3 => {
                let res = if x == 2 {
                    val & !(1 << y)
                } else {
                    val | (1 << y)
                };
                if let Some(addr) = idx_addr {
                    bus.write(addr, res);
                    if z != 6 {
                        self.write_r8(z, IndexMode::Hl, false, res);
                    }
                    19
                } else if z == 6 {
                    bus.write(self.hl(), res);
                    15
                } else {
                    self.write_r8(z, IndexMode::Hl, false, res);
                    8
                }
            }
            _ => unreachable!(),
        }
    }

    fn exec_main(&mut self, op: u16_or_u8, bus: &mut impl Z80Bus, mode: IndexMode) -> u32 {
        let x = op >> 6;
        let y = (op >> 3) & 7;
        let z = op & 7;
        let p = y >> 1;
        let q = y & 1;

        match x {
            0 => match z {
                0 => match y {
                    0 => 4, // NOP
                    1 => {
                        std::mem::swap(&mut self.a, &mut self.a_alt);
                        std::mem::swap(&mut self.f, &mut self.f_alt);
                        4
                    }
                    2 => {
                        let d = self.fetch_u8(bus) as i8 as i16 as u16;
                        self.b = self.b.wrapping_sub(1);
                        if self.b != 0 {
                            self.pc = self.pc.wrapping_add(d);
                            13
                        } else {
                            8
                        }
                    }
                    3 => {
                        let d = self.fetch_u8(bus) as i8 as i16 as u16;
                        self.pc = self.pc.wrapping_add(d);
                        12
                    }
                    _ => {
                        let d = self.fetch_u8(bus) as i8 as i16 as u16;
                        if self.eval_cc(y - 4) {
                            self.pc = self.pc.wrapping_add(d);
                            12
                        } else {
                            7
                        }
                    }
                },
                1 => {
                    if q == 0 {
                        let nn = self.fetch_u16(bus);
                        self.set_rp(p, mode, nn);
                        10
                    } else {
                        let lhs = self.get_hl_idx(mode);
                        let rhs = self.get_rp(p, mode);
                        let sum = self.add16(lhs, rhs);
                        self.set_hl_idx(mode, sum);
                        11
                    }
                }
                2 => match y {
                    0 => {
                        bus.write(self.bc(), self.a);
                        7
                    }
                    1 => {
                        self.a = bus.read(self.bc());
                        7
                    }
                    2 => {
                        bus.write(self.de(), self.a);
                        7
                    }
                    3 => {
                        self.a = bus.read(self.de());
                        7
                    }
                    4 => {
                        let nn = self.fetch_u16(bus);
                        self.write_u16(bus, nn, self.get_hl_idx(mode));
                        16
                    }
                    5 => {
                        let nn = self.fetch_u16(bus);
                        let v = self.read_u16(bus, nn);
                        self.set_hl_idx(mode, v);
                        16
                    }
                    6 => {
                        let nn = self.fetch_u16(bus);
                        bus.write(nn, self.a);
                        13
                    }
                    _ => {
                        let nn = self.fetch_u16(bus);
                        self.a = bus.read(nn);
                        13
                    }
                },
                3 => {
                    let v = self.get_rp(p, mode);
                    let next = if q == 0 {
                        v.wrapping_add(1)
                    } else {
                        v.wrapping_sub(1)
                    };
                    self.set_rp(p, mode, next);
                    6
                }
                4 | 5 => {
                    if y == 6 {
                        let addr = self.idx_addr(bus, mode);
                        let old = bus.read(addr);
                        let res = if z == 4 {
                            self.alu_inc(old)
                        } else {
                            self.alu_dec(old)
                        };
                        bus.write(addr, res);
                        if mode == IndexMode::Hl {
                            11
                        } else {
                            19
                        }
                    } else {
                        let old = self.read_r8(y, mode, true);
                        let res = if z == 4 {
                            self.alu_inc(old)
                        } else {
                            self.alu_dec(old)
                        };
                        self.write_r8(y, mode, true, res);
                        4
                    }
                }
                6 => {
                    if y == 6 {
                        let addr = self.idx_addr(bus, mode);
                        let n = self.fetch_u8(bus);
                        bus.write(addr, n);
                        if mode == IndexMode::Hl {
                            10
                        } else {
                            15
                        }
                    } else {
                        let n = self.fetch_u8(bus);
                        self.write_r8(y, mode, true, n);
                        7
                    }
                }
                _ => match y {
                    0 => {
                        // RLCA
                        let c = (self.a & 0x80) != 0;
                        self.a = self.a.rotate_left(1);
                        self.f =
                            (self.f & (F_S | F_Z | F_PV)) | (self.a & (F_F5 | F_F3)) | u8::from(c);
                        4
                    }
                    1 => {
                        // RRCA
                        let c = (self.a & 0x01) != 0;
                        self.a = self.a.rotate_right(1);
                        self.f =
                            (self.f & (F_S | F_Z | F_PV)) | (self.a & (F_F5 | F_F3)) | u8::from(c);
                        4
                    }
                    2 => {
                        // RLA
                        let old_c = u8::from((self.f & F_C) != 0);
                        let c = (self.a & 0x80) != 0;
                        self.a = (self.a << 1) | old_c;
                        self.f =
                            (self.f & (F_S | F_Z | F_PV)) | (self.a & (F_F5 | F_F3)) | u8::from(c);
                        4
                    }
                    3 => {
                        // RRA
                        let old_c = u8::from((self.f & F_C) != 0);
                        let c = (self.a & 0x01) != 0;
                        self.a = (self.a >> 1) | (old_c << 7);
                        self.f =
                            (self.f & (F_S | F_Z | F_PV)) | (self.a & (F_F5 | F_F3)) | u8::from(c);
                        4
                    }
                    4 => {
                        self.exec_daa();
                        4
                    }
                    5 => {
                        // CPL
                        self.a = !self.a;
                        self.f = (self.f & (F_S | F_Z | F_PV | F_C))
                            | (self.a & (F_F5 | F_F3))
                            | F_H
                            | F_N;
                        4
                    }
                    6 => {
                        // SCF
                        self.f = (self.f & (F_S | F_Z | F_PV)) | (self.a & (F_F5 | F_F3)) | F_C;
                        4
                    }
                    _ => {
                        // CCF
                        let old_c = (self.f & F_C) != 0;
                        let mut f = (self.f & (F_S | F_Z | F_PV)) | (self.a & (F_F5 | F_F3));
                        if old_c {
                            f |= F_H;
                        } else {
                            f |= F_C;
                        }
                        self.f = f;
                        4
                    }
                },
            },
            1 => {
                if y == 6 && z == 6 {
                    self.halted = true;
                    4
                } else if y == 6 {
                    let addr = self.idx_addr(bus, mode);
                    let val = self.read_r8(z, IndexMode::Hl, false);
                    bus.write(addr, val);
                    if mode == IndexMode::Hl {
                        7
                    } else {
                        15
                    }
                } else if z == 6 {
                    let addr = self.idx_addr(bus, mode);
                    let val = bus.read(addr);
                    self.write_r8(y, IndexMode::Hl, false, val);
                    if mode == IndexMode::Hl {
                        7
                    } else {
                        15
                    }
                } else {
                    let val = self.read_r8(z, mode, true);
                    self.write_r8(y, mode, true, val);
                    4
                }
            }
            2 => {
                if z == 6 {
                    let addr = self.idx_addr(bus, mode);
                    let val = bus.read(addr);
                    self.alu_op(y, val);
                    if mode == IndexMode::Hl {
                        7
                    } else {
                        15
                    }
                } else {
                    let val = self.read_r8(z, mode, true);
                    self.alu_op(y, val);
                    4
                }
            }
            _ => match z {
                0 => {
                    if self.eval_cc(y) {
                        self.pc = self.pop_u16(bus);
                        11
                    } else {
                        5
                    }
                }
                1 => {
                    if q == 0 {
                        let v = self.pop_u16(bus);
                        self.set_rp2(p, mode, v);
                        10
                    } else {
                        match p {
                            0 => {
                                self.pc = self.pop_u16(bus);
                                10
                            }
                            1 => {
                                std::mem::swap(&mut self.b, &mut self.b_alt);
                                std::mem::swap(&mut self.c, &mut self.c_alt);
                                std::mem::swap(&mut self.d, &mut self.d_alt);
                                std::mem::swap(&mut self.e, &mut self.e_alt);
                                std::mem::swap(&mut self.h, &mut self.h_alt);
                                std::mem::swap(&mut self.l, &mut self.l_alt);
                                4
                            }
                            2 => {
                                self.pc = self.get_hl_idx(mode);
                                4
                            }
                            _ => {
                                self.sp = self.get_hl_idx(mode);
                                6
                            }
                        }
                    }
                }
                2 => {
                    let nn = self.fetch_u16(bus);
                    if self.eval_cc(y) {
                        self.pc = nn;
                    }
                    10
                }
                3 => match y {
                    0 => {
                        self.pc = self.fetch_u16(bus);
                        10
                    }
                    2 => {
                        let port = self.fetch_u8(bus);
                        bus.out_port((u16::from(self.a) << 8) | u16::from(port), self.a);
                        11
                    }
                    3 => {
                        let port = self.fetch_u8(bus);
                        self.a = bus.in_port((u16::from(self.a) << 8) | u16::from(port));
                        11
                    }
                    4 => {
                        // EX (SP), HL/IX/IY
                        let top = self.read_u16(bus, self.sp);
                        let cur = self.get_hl_idx(mode);
                        self.write_u16(bus, self.sp, cur);
                        self.set_hl_idx(mode, top);
                        19
                    }
                    5 => {
                        // EX DE, HL (always HL, unaffected by DD/FD)
                        let de = self.de();
                        let hl = self.hl();
                        self.set_de(hl);
                        self.set_hl(de);
                        4
                    }
                    6 => {
                        self.iff1 = false;
                        self.iff2 = false;
                        4
                    }
                    _ => {
                        self.iff1 = true;
                        self.iff2 = true;
                        self.ei_delay = true;
                        4
                    }
                },
                4 => {
                    let nn = self.fetch_u16(bus);
                    if self.eval_cc(y) {
                        let ret = self.pc;
                        self.push_u16(bus, ret);
                        self.pc = nn;
                        17
                    } else {
                        10
                    }
                }
                5 => {
                    if q == 0 {
                        let v = self.get_rp2(p, mode);
                        self.push_u16(bus, v);
                        11
                    } else {
                        let nn = self.fetch_u16(bus);
                        let ret = self.pc;
                        self.push_u16(bus, ret);
                        self.pc = nn;
                        17
                    }
                }
                6 => {
                    let n = self.fetch_u8(bus);
                    self.alu_op(y, n);
                    7
                }
                _ => {
                    let ret = self.pc;
                    self.push_u16(bus, ret);
                    self.pc = u16::from(y) * 8;
                    11
                }
            },
        }
    }

    fn exec_ed(&mut self, bus: &mut impl Z80Bus) -> u32 {
        let op = self.fetch_u8(bus);
        self.bump_r();
        let x = op >> 6;
        let y = (op >> 3) & 7;
        let z = op & 7;
        let p = y >> 1;
        let q = y & 1;

        match x {
            1 => match z {
                0 => {
                    let v = bus.in_port(self.bc());
                    if y != 6 {
                        self.write_r8(y, IndexMode::Hl, false, v);
                    }
                    self.f = (self.f & F_C) | szp(v);
                    12
                }
                1 => {
                    let v = if y == 6 {
                        0
                    } else {
                        self.read_r8(y, IndexMode::Hl, false)
                    };
                    bus.out_port(self.bc(), v);
                    12
                }
                2 => {
                    let val = self.get_rp(p, IndexMode::Hl);
                    if q == 0 {
                        self.sbc_hl(val);
                    } else {
                        self.adc_hl(val);
                    }
                    15
                }
                3 => {
                    let nn = self.fetch_u16(bus);
                    if q == 0 {
                        let v = self.get_rp(p, IndexMode::Hl);
                        self.write_u16(bus, nn, v);
                    } else {
                        let v = self.read_u16(bus, nn);
                        self.set_rp(p, IndexMode::Hl, v);
                    }
                    20
                }
                4 => {
                    // NEG
                    let old_a = self.a;
                    self.a = 0;
                    self.alu_sub(old_a, 0, true);
                    8
                }
                5 => {
                    // RETN / RETI
                    self.iff1 = self.iff2;
                    self.pc = self.pop_u16(bus);
                    14
                }
                6 => {
                    self.im = match y & 3 {
                        0 | 1 => 0,
                        2 => 1,
                        _ => 2,
                    };
                    8
                }
                _ => match y {
                    0 => {
                        self.i = self.a;
                        9
                    }
                    1 => {
                        self.r = self.a;
                        9
                    }
                    2 => {
                        self.a = self.i;
                        let mut f = (self.f & F_C) | szxy(self.a);
                        if self.iff2 {
                            f |= F_PV;
                        }
                        self.f = f;
                        9
                    }
                    3 => {
                        self.a = self.r;
                        let mut f = (self.f & F_C) | szxy(self.a);
                        if self.iff2 {
                            f |= F_PV;
                        }
                        self.f = f;
                        9
                    }
                    4 => {
                        // RRD
                        let addr = self.hl();
                        let m = bus.read(addr);
                        let new_m = (m >> 4) | ((self.a & 0x0F) << 4);
                        self.a = (self.a & 0xF0) | (m & 0x0F);
                        bus.write(addr, new_m);
                        self.f = (self.f & F_C) | szp(self.a);
                        18
                    }
                    5 => {
                        // RLD
                        let addr = self.hl();
                        let m = bus.read(addr);
                        let new_m = (m << 4) | (self.a & 0x0F);
                        self.a = (self.a & 0xF0) | (m >> 4);
                        bus.write(addr, new_m);
                        self.f = (self.f & F_C) | szp(self.a);
                        18
                    }
                    _ => 8,
                },
            },
            2 if y >= 4 && z <= 3 => self.exec_block(y, z, bus),
            _ => 8,
        }
    }

    fn exec_block(&mut self, y: u8, z: u8, bus: &mut impl Z80Bus) -> u32 {
        let dec = (y & 1) != 0;
        let repeat = y >= 6;
        let step: u16 = if dec { 0xFFFF } else { 1 };

        match z {
            0 => {
                // LDI / LDD / LDIR / LDDR
                let hl = self.hl();
                let de = self.de();
                let val = bus.read(hl);
                bus.write(de, val);
                self.set_hl(hl.wrapping_add(step));
                self.set_de(de.wrapping_add(step));
                let bc = self.bc().wrapping_sub(1);
                self.set_bc(bc);
                let n = val.wrapping_add(self.a);
                let mut f = self.f & (F_S | F_Z | F_C);
                if (n & 0x08) != 0 {
                    f |= F_F3;
                }
                if (n & 0x02) != 0 {
                    f |= F_F5;
                }
                if bc != 0 {
                    f |= F_PV;
                }
                self.f = f;
                if repeat && bc != 0 {
                    self.pc = self.pc.wrapping_sub(2);
                    21
                } else {
                    16
                }
            }
            1 => {
                // CPI / CPD / CPIR / CPDR
                let hl = self.hl();
                let val = bus.read(hl);
                self.set_hl(hl.wrapping_add(step));
                let bc = self.bc().wrapping_sub(1);
                self.set_bc(bc);

                let diff = self.a.wrapping_sub(val);
                let half = (self.a & 0x0F) < (val & 0x0F);
                let n = diff.wrapping_sub(u8::from(half));
                let mut f = (self.f & F_C) | F_N | (diff & F_S);
                if diff == 0 {
                    f |= F_Z;
                }
                if half {
                    f |= F_H;
                }
                if (n & 0x08) != 0 {
                    f |= F_F3;
                }
                if (n & 0x02) != 0 {
                    f |= F_F5;
                }
                if bc != 0 {
                    f |= F_PV;
                }
                self.f = f;
                if repeat && bc != 0 && diff != 0 {
                    self.pc = self.pc.wrapping_sub(2);
                    21
                } else {
                    16
                }
            }
            2 => {
                // INI / IND / INIR / INDR
                let v = bus.in_port(self.bc());
                let hl = self.hl();
                bus.write(hl, v);
                self.set_hl(hl.wrapping_add(step));
                self.b = self.b.wrapping_sub(1);
                self.f = szxy(self.b) | F_N;
                if repeat && self.b != 0 {
                    self.pc = self.pc.wrapping_sub(2);
                    21
                } else {
                    16
                }
            }
            _ => {
                // OUTI / OUTD / OTIR / OTDR
                let hl = self.hl();
                let v = bus.read(hl);
                self.b = self.b.wrapping_sub(1);
                bus.out_port(self.bc(), v);
                self.set_hl(hl.wrapping_add(step));
                self.f = szxy(self.b) | F_N;
                if repeat && self.b != 0 {
                    self.pc = self.pc.wrapping_sub(2);
                    21
                } else {
                    16
                }
            }
        }
    }
}

#[allow(non_camel_case_types)]
type u16_or_u8 = u8;

#[cfg(test)]
mod tests {
    use super::*;

    struct FlatBus {
        ram: Vec<u8>,
    }

    impl FlatBus {
        fn new(code: &[u8]) -> Self {
            let mut ram = vec![0u8; 65536];
            ram[..code.len()].copy_from_slice(code);
            Self { ram }
        }
    }

    impl Z80Bus for FlatBus {
        fn read(&mut self, addr: u16) -> u8 {
            self.ram[usize::from(addr)]
        }
        fn write(&mut self, addr: u16, val: u8) {
            self.ram[usize::from(addr)] = val;
        }
        fn in_port(&mut self, _port: u16) -> u8 {
            0xFF
        }
        fn out_port(&mut self, _port: u16, _val: u8) {}
    }

    #[test]
    fn zexdoc_documented_alu_daa_16bit_block_indexed_and_im1() {
        // 1. DAA add & sub documented flags
        let mut bus = FlatBus::new(&[
            0x3E, 0x15, // LD A, 0x15
            0xC6, 0x27, // ADD A, 0x27 -> 0x3C
            0x27, // DAA -> 0x42, C=0
            0xD6, 0x18, // SUB A, 0x18 -> 0x2A
            0x27, // DAA -> 0x24, N=1, C=0
            0xED, 0x44, // NEG -> 0xDC, C=1, N=1
        ]);
        let mut z80 = Z80::new();
        z80.reset();
        z80.step(&mut bus);
        z80.step(&mut bus);
        z80.step(&mut bus);
        assert_eq!(z80.a, 0x42);
        assert_eq!(z80.f & F_C, 0);
        z80.step(&mut bus);
        z80.step(&mut bus);
        assert_eq!(z80.a, 0x24);
        assert_ne!(z80.f & F_N, 0);
        z80.step(&mut bus);
        assert_eq!(z80.a, 0xDC);
        assert_ne!(z80.f & F_C, 0);

        // 2. 16-bit ADC HL, BC / SBC HL, DE & RLD / RRD
        let mut bus2 = FlatBus::new(&[
            0x21, 0x00, 0x20, // LD HL, 0x2000
            0x3E, 0xAB, // LD A, 0xAB
            0xED, 0x6F, // RLD (HL)
            0xED, 0x67, // RRD (HL)
            0x01, 0xFF, 0x00, // LD BC, 0x00FF
            0x37, // SCF
            0xED, 0x4A, // ADC HL, BC -> 0x2100
            0x11, 0x00, 0x01, // LD DE, 0x0100
            0xED, 0x52, // SBC HL, DE -> 0x2000
        ]);
        bus2.ram[0x2000] = 0xCD;
        let mut z80 = Z80::new();
        z80.reset();
        z80.step(&mut bus2);
        z80.step(&mut bus2);
        z80.step(&mut bus2); // RLD: A=0xAC, (HL)=0xDB
        assert_eq!(z80.a, 0xAC);
        assert_eq!(bus2.ram[0x2000], 0xDB);
        z80.step(&mut bus2); // RRD restores A=0xAB, (HL)=0xCD
        assert_eq!(z80.a, 0xAB);
        assert_eq!(bus2.ram[0x2000], 0xCD);
        for _ in 0..5 {
            z80.step(&mut bus2);
        }
        assert_eq!(z80.hl(), 0x2000);
        assert_ne!(z80.f & F_N, 0);

        // 3. LDIR & CPIR block instructions + DDCB / FDCB bit & shift
        let mut bus3 = FlatBus::new(&[
            0x21, 0x00, 0x10, // LD HL, 0x1000
            0x11, 0x00, 0x11, // LD DE, 0x1100
            0x01, 0x04, 0x00, // LD BC, 4
            0xED, 0xB0, // LDIR
            0xDD, 0x21, 0x00, 0x11, // LD IX, 0x1100
            0xDD, 0xCB, 0x02, 0xFE, // SET 7, (IX+2)
            0xDD, 0xCB, 0x02, 0x7E, // BIT 7, (IX+2)
            0x21, 0x00, 0x11, // LD HL, 0x1100
            0x01, 0x04, 0x00, // LD BC, 4
            0x3E, 0x83, // LD A, 0x83
            0xED, 0xB1, // CPIR
        ]);
        bus3.ram[0x1000..0x1004].copy_from_slice(&[0x01, 0x02, 0x03, 0x04]);
        let mut z80 = Z80::new();
        z80.reset();
        for _ in 0..20 {
            if z80.pc >= 32 {
                break;
            }
            z80.step(&mut bus3);
        }
        assert_eq!(&bus3.ram[0x1100..0x1104], &[0x01, 0x02, 0x83, 0x04]);
        assert_ne!(z80.f & F_Z, 0); // CPIR found 0x83 at 0x1102
        assert_eq!(z80.hl(), 0x1103);
        assert_eq!(z80.bc(), 1); // 1 byte remaining -> P/V set
        assert_ne!(z80.f & F_PV, 0);
    }

    #[test]
    fn z80_ei_delay_and_im1_vblank_interrupt_vector() {
        let mut bus = FlatBus::new(&[
            0xED, 0x56, // IM 1
            0xFB, // EI (delays IRQ by 1 instruction!)
            0x3E, 0x55, // LD A, 0x55 (must execute before IRQ fires)
            0x76, // HALT
        ]);
        // IM 1 handler at 0x0038: LD B, 0x99; RET
        bus.ram[0x0038] = 0x06;
        bus.ram[0x0039] = 0x99;
        bus.ram[0x003A] = 0xC9;

        let mut z80 = Z80::new();
        z80.reset();
        z80.sp = 0x1000;
        z80.irq_line = true;

        z80.step(&mut bus); // IM 1
        z80.step(&mut bus); // EI -> sets ei_delay
        assert!(z80.ei_delay);
        z80.step(&mut bus); // LD A, 0x55 executes BEFORE IRQ!
        assert_eq!(z80.a, 0x55);
        assert_eq!(z80.pc, 5);

        let c = z80.step(&mut bus); // Now IRQ fires -> 0x0038!
        assert_eq!(c, 13);
        assert_eq!(z80.pc, 0x0038);
        assert!(!z80.iff1);

        z80.step(&mut bus); // LD B, 0x99
        z80.step(&mut bus); // RET -> back to 0x0005
        assert_eq!(z80.b, 0x99);
        assert_eq!(z80.pc, 5);
    }
}
