//! Execution handlers for Motorola 68000 core instruction groups (WO-002).

use super::decode::OpKind;
use super::ea::EaLocation;
use super::exceptions::{VEC_ILLEGAL, VEC_LINE_A, VEC_LINE_F, VEC_TRAPV};
use super::flags::{
    add_with_flags, addx_with_flags, eval_cond, set_nz_clear_vc, sub_with_flags, subx_with_flags,
    FLAG_C, FLAG_N, FLAG_V, FLAG_X, FLAG_Z,
};
use super::{M68k, M68kBus, Size};

impl M68k {
    /// Executes one decoded instruction and returns `(cycles, trapped)`.
    pub(crate) fn exec_op(
        &mut self,
        op: u16,
        kind: OpKind,
        opcode_pc: u32,
        bus: &mut impl M68kBus,
    ) -> (u32, bool) {
        let cycles = match kind {
            OpKind::OriToCcr => {
                let imm = (self.fetch_u16(bus) & 0x001F) as u8;
                self.set_ccr((self.sr as u8) | imm);
                20
            }
            OpKind::OriToSr => {
                if let Some(c) = self.check_supervisor(opcode_pc, bus) {
                    return (c, true);
                }
                let imm = self.fetch_u16(bus);
                self.set_sr(self.sr | imm);
                20
            }
            OpKind::AndiToCcr => {
                let imm = (self.fetch_u16(bus) & 0x001F) as u8;
                self.set_ccr((self.sr as u8) & imm);
                20
            }
            OpKind::AndiToSr => {
                if let Some(c) = self.check_supervisor(opcode_pc, bus) {
                    return (c, true);
                }
                let imm = self.fetch_u16(bus);
                self.set_sr(self.sr & imm);
                20
            }
            OpKind::EoriToCcr => {
                let imm = (self.fetch_u16(bus) & 0x001F) as u8;
                self.set_ccr((self.sr as u8) ^ imm);
                20
            }
            OpKind::EoriToSr => {
                if let Some(c) = self.check_supervisor(opcode_pc, bus) {
                    return (c, true);
                }
                let imm = self.fetch_u16(bus);
                self.set_sr(self.sr ^ imm);
                20
            }
            OpKind::Ori => self.exec_imm_alu(op, bus, ImmAlu::Or),
            OpKind::Andi => self.exec_imm_alu(op, bus, ImmAlu::And),
            OpKind::Subi => self.exec_imm_alu(op, bus, ImmAlu::Sub),
            OpKind::Addi => self.exec_imm_alu(op, bus, ImmAlu::Add),
            OpKind::Eori => self.exec_imm_alu(op, bus, ImmAlu::Eor),
            OpKind::Cmpi => self.exec_imm_alu(op, bus, ImmAlu::Cmp),
            OpKind::BitStatic => self.exec_bit_op(op, bus, true),
            OpKind::BitDynamic => self.exec_bit_op(op, bus, false),
            OpKind::Movep => self.exec_movep(op, bus),
            OpKind::Move => self.exec_move(op, bus),
            OpKind::Movea => self.exec_movea(op, bus),
            OpKind::Negx => self.exec_negx(op, bus),
            OpKind::Clr => self.exec_clr(op, bus),
            OpKind::Neg => self.exec_neg(op, bus),
            OpKind::Not => self.exec_not(op, bus),
            OpKind::Nbcd => self.exec_nbcd(op, bus),
            OpKind::MoveFromSr => {
                let mode = ((op >> 3) & 7) as u8;
                let reg = (op & 7) as u8;
                let loc = self.resolve_ea(bus, mode, reg, Size::Word);
                let sr = self.sr;
                self.write_loc(bus, loc, Size::Word, u32::from(sr));
                if mode == 0 {
                    6
                } else {
                    8 + Self::ea_cycles(mode, reg, Size::Word)
                }
            }
            OpKind::MoveToCcr => {
                let mode = ((op >> 3) & 7) as u8;
                let reg = (op & 7) as u8;
                let loc = self.resolve_ea(bus, mode, reg, Size::Word);
                let val = self.read_loc(bus, loc, Size::Word);
                self.set_ccr(val as u8);
                12 + Self::ea_cycles(mode, reg, Size::Word)
            }
            OpKind::MoveToSr => {
                if let Some(c) = self.check_supervisor(opcode_pc, bus) {
                    return (c, true);
                }
                let mode = ((op >> 3) & 7) as u8;
                let reg = (op & 7) as u8;
                let loc = self.resolve_ea(bus, mode, reg, Size::Word);
                let val = self.read_loc(bus, loc, Size::Word) as u16;
                self.set_sr(val);
                12 + Self::ea_cycles(mode, reg, Size::Word)
            }
            OpKind::Swap => {
                let r = (op & 7) as usize;
                let v = self.d[r].rotate_left(16);
                self.d[r] = v;
                set_nz_clear_vc(&mut self.sr, v, Size::Long);
                4
            }
            OpKind::Pea => {
                let mode = ((op >> 3) & 7) as u8;
                let reg = (op & 7) as u8;
                let addr = self.resolve_control_addr(bus, mode, reg);
                self.push_u32(bus, addr);
                12 + Self::ea_cycles(mode, reg, Size::Long)
            }
            OpKind::Ext => {
                let r = (op & 7) as usize;
                if (op & 0x0040) == 0 {
                    let res = (self.d[r] as u8 as i8 as i16 as u16) as u32;
                    self.d[r] = (self.d[r] & 0xFFFF_0000) | res;
                    set_nz_clear_vc(&mut self.sr, res, Size::Word);
                } else {
                    let res = (self.d[r] as u16 as i16 as i32) as u32;
                    self.d[r] = res;
                    set_nz_clear_vc(&mut self.sr, res, Size::Long);
                }
                4
            }
            OpKind::Movem => self.exec_movem(op, bus),
            OpKind::Tst => {
                let size = Size::from_bits(((op >> 6) & 3) as u8);
                let mode = ((op >> 3) & 7) as u8;
                let reg = (op & 7) as u8;
                let loc = self.resolve_ea(bus, mode, reg, size);
                let val = self.read_loc(bus, loc, size);
                set_nz_clear_vc(&mut self.sr, val, size);
                4 + Self::ea_cycles(mode, reg, size)
            }
            OpKind::Tas => self.exec_tas(op, bus),
            OpKind::Illegal => {
                self.pc = opcode_pc;
                return (self.raise_exception(VEC_ILLEGAL, opcode_pc, bus), true);
            }
            OpKind::Trap => {
                let vec = 32 + ((op & 0xF) as u8);
                return (self.raise_exception(vec, self.pc, bus), true);
            }
            OpKind::Link => {
                let r = (op & 7) as usize;
                let disp = self.fetch_u16(bus) as i16 as i32 as u32;
                let reg_val = self.a[r];
                self.push_u32(bus, reg_val);
                let sp = self.a[7];
                self.a[r] = sp;
                self.a[7] = sp.wrapping_add(disp);
                16
            }
            OpKind::Unlk => {
                let r = (op & 7) as usize;
                self.a[7] = self.a[r];
                self.a[r] = self.pop_u32(bus);
                12
            }
            OpKind::MoveUsp => {
                if let Some(c) = self.check_supervisor(opcode_pc, bus) {
                    return (c, true);
                }
                let r = (op & 7) as usize;
                if (op & 0x0008) == 0 {
                    self.usp = self.a[r];
                } else {
                    self.a[r] = self.usp;
                }
                4
            }
            OpKind::Reset => {
                if let Some(c) = self.check_supervisor(opcode_pc, bus) {
                    return (c, true);
                }
                132
            }
            OpKind::Nop => 4,
            OpKind::Stop => {
                if let Some(c) = self.check_supervisor(opcode_pc, bus) {
                    return (c, true);
                }
                let imm = self.fetch_u16(bus);
                self.set_sr(imm);
                self.stopped = true;
                4
            }
            OpKind::Rte => {
                if let Some(c) = self.check_supervisor(opcode_pc, bus) {
                    return (c, true);
                }
                let new_sr = self.pop_u16(bus);
                let new_pc = self.pop_u32(bus);
                self.pc = new_pc;
                self.set_sr(new_sr);
                20
            }
            OpKind::Rts => {
                self.pc = self.pop_u32(bus);
                16
            }
            OpKind::Trapv => {
                if (self.sr & FLAG_V) != 0 {
                    return (self.raise_exception(VEC_TRAPV, self.pc, bus), true);
                }
                4
            }
            OpKind::Rtr => {
                let ccr = self.pop_u16(bus) as u8;
                self.set_ccr(ccr);
                self.pc = self.pop_u32(bus);
                20
            }
            OpKind::Jsr => {
                let mode = ((op >> 3) & 7) as u8;
                let reg = (op & 7) as u8;
                let target = self.resolve_control_addr(bus, mode, reg);
                let ret = self.pc;
                self.push_u32(bus, ret);
                self.pc = target;
                16 + Self::ea_cycles(mode, reg, Size::Word)
            }
            OpKind::Jmp => {
                let mode = ((op >> 3) & 7) as u8;
                let reg = (op & 7) as u8;
                self.pc = self.resolve_control_addr(bus, mode, reg);
                8 + Self::ea_cycles(mode, reg, Size::Word)
            }
            OpKind::Chk => return self.exec_chk(op, bus),
            OpKind::Lea => {
                let dst = ((op >> 9) & 7) as usize;
                let mode = ((op >> 3) & 7) as u8;
                let reg = (op & 7) as u8;
                self.a[dst] = self.resolve_control_addr(bus, mode, reg);
                4 + Self::ea_cycles(mode, reg, Size::Word)
            }
            OpKind::Addq => self.exec_quick(op, bus, true),
            OpKind::Subq => self.exec_quick(op, bus, false),
            OpKind::Scc => {
                let cc = ((op >> 8) & 0xF) as u8;
                let mode = ((op >> 3) & 7) as u8;
                let reg = (op & 7) as u8;
                let cond = eval_cond(cc, self.sr);
                let loc = self.resolve_ea(bus, mode, reg, Size::Byte);
                self.write_loc(bus, loc, Size::Byte, if cond { 0xFF } else { 0x00 });
                if mode == 0 {
                    if cond {
                        6
                    } else {
                        4
                    }
                } else {
                    8 + Self::ea_cycles(mode, reg, Size::Byte)
                }
            }
            OpKind::Dbcc => {
                let cc = ((op >> 8) & 0xF) as u8;
                let r = (op & 7) as usize;
                let ext_pc = self.pc;
                let disp = self.fetch_u16(bus) as i16 as i32 as u32;
                if eval_cond(cc, self.sr) {
                    12
                } else {
                    let low = (self.d[r] as u16).wrapping_sub(1);
                    self.d[r] = (self.d[r] & 0xFFFF_0000) | u32::from(low);
                    if low != 0xFFFF {
                        self.pc = ext_pc.wrapping_add(disp);
                        10
                    } else {
                        14
                    }
                }
            }
            OpKind::Bcc => {
                let cc = ((op >> 8) & 0xF) as u8;
                let base_pc = self.pc;
                let disp8 = (op & 0xFF) as u8;
                let (disp, is_word) = if disp8 == 0 {
                    (self.fetch_u16(bus) as i16 as i32 as u32, true)
                } else {
                    (disp8 as i8 as i32 as u32, false)
                };
                if cc == 1 {
                    // BSR
                    let ret = self.pc;
                    self.push_u32(bus, ret);
                    self.pc = base_pc.wrapping_add(disp);
                    18
                } else if cc == 0 || eval_cond(cc, self.sr) {
                    self.pc = base_pc.wrapping_add(disp);
                    10
                } else if is_word {
                    12
                } else {
                    8
                }
            }
            OpKind::Moveq => {
                let dst = ((op >> 9) & 7) as usize;
                let val = (op as u8 as i8 as i32) as u32;
                self.d[dst] = val;
                set_nz_clear_vc(&mut self.sr, val, Size::Long);
                4
            }
            OpKind::Or => self.exec_logic(op, bus, LogicOp::Or),
            OpKind::Sbcd => self.exec_abcd_sbcd(op, bus, false),
            OpKind::Divu => return self.exec_divu(op, bus),
            OpKind::Divs => return self.exec_divs(op, bus),
            OpKind::And => self.exec_logic(op, bus, LogicOp::And),
            OpKind::Abcd => self.exec_abcd_sbcd(op, bus, true),
            OpKind::Mulu => self.exec_mulu(op, bus),
            OpKind::Muls => self.exec_muls(op, bus),
            OpKind::Eor => self.exec_eor(op, bus),
            OpKind::Sub => self.exec_add_sub(op, bus, false),
            OpKind::Add => self.exec_add_sub(op, bus, true),
            OpKind::Suba => self.exec_adda_suba(op, bus, false),
            OpKind::Adda => self.exec_adda_suba(op, bus, true),
            OpKind::Subx => self.exec_addx_subx(op, bus, false),
            OpKind::Addx => self.exec_addx_subx(op, bus, true),
            OpKind::LineA => {
                self.pc = opcode_pc;
                return (self.raise_exception(VEC_LINE_A, opcode_pc, bus), true);
            }
            OpKind::LineF => {
                self.pc = opcode_pc;
                return (self.raise_exception(VEC_LINE_F, opcode_pc, bus), true);
            }
            OpKind::Cmp => self.exec_cmp(op, bus),
            OpKind::Cmpa => self.exec_cmpa(op, bus),
            OpKind::Cmpm => self.exec_cmpm(op, bus),
            OpKind::Exg => {
                let rx = ((op >> 9) & 7) as usize;
                let ry = (op & 7) as usize;
                match (op >> 3) & 0x1F {
                    0x08 => self.d.swap(rx, ry),
                    0x09 => self.a.swap(rx, ry),
                    0x11 => std::mem::swap(&mut self.d[rx], &mut self.a[ry]),
                    _ => {}
                }
                6
            }
            OpKind::ShiftReg => self.exec_shift_reg(op),
            OpKind::ShiftMem => self.exec_shift_mem(op, bus),
            OpKind::Unimplemented => {
                self.pc = opcode_pc;
                return (self.raise_exception(VEC_ILLEGAL, opcode_pc, bus), true);
            }
        };
        (cycles, false)
    }

    fn exec_imm_alu(&mut self, op: u16, bus: &mut impl M68kBus, kind: ImmAlu) -> u32 {
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let imm = match size {
            Size::Byte => u32::from(self.fetch_u16(bus) & 0x00FF),
            Size::Word => u32::from(self.fetch_u16(bus)),
            Size::Long => self.fetch_u32(bus),
        };
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        let dst = self.read_loc(bus, loc, size);

        match kind {
            ImmAlu::Or => {
                let res = (dst | imm) & size.mask();
                set_nz_clear_vc(&mut self.sr, res, size);
                self.write_loc(bus, loc, size, res);
            }
            ImmAlu::And => {
                let res = (dst & imm) & size.mask();
                set_nz_clear_vc(&mut self.sr, res, size);
                self.write_loc(bus, loc, size, res);
            }
            ImmAlu::Eor => {
                let res = (dst ^ imm) & size.mask();
                set_nz_clear_vc(&mut self.sr, res, size);
                self.write_loc(bus, loc, size, res);
            }
            ImmAlu::Add => {
                let res = add_with_flags(&mut self.sr, dst, imm, size);
                self.write_loc(bus, loc, size, res);
            }
            ImmAlu::Sub => {
                let res = sub_with_flags(&mut self.sr, dst, imm, size, true);
                self.write_loc(bus, loc, size, res);
            }
            ImmAlu::Cmp => {
                let _ = sub_with_flags(&mut self.sr, dst, imm, size, false);
            }
        }

        let base = if matches!(size, Size::Long) { 16 } else { 8 };
        base + Self::ea_cycles(mode, reg, size)
    }

    fn exec_bit_op(&mut self, op: u16, bus: &mut impl M68kBus, is_static: bool) -> u32 {
        let bit_num = if is_static {
            self.fetch_u16(bus) as u32
        } else {
            self.d[((op >> 9) & 7) as usize]
        };
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let (size, bit_idx) = if mode == 0 {
            (Size::Long, bit_num & 31)
        } else {
            (Size::Byte, bit_num & 7)
        };
        let loc = self.resolve_ea(bus, mode, reg, size);
        let val = self.read_loc(bus, loc, size);
        let mask = 1u32 << bit_idx;
        if (val & mask) == 0 {
            self.sr |= FLAG_Z;
        } else {
            self.sr &= !FLAG_Z;
        }
        match (op >> 6) & 3 {
            0 => {}                                           // BTST
            1 => self.write_loc(bus, loc, size, val ^ mask),  // BCHG
            2 => self.write_loc(bus, loc, size, val & !mask), // BCLR
            3 => self.write_loc(bus, loc, size, val | mask),  // BSET
            _ => unreachable!(),
        }
        let base = if is_static { 12 } else { 8 };
        base + Self::ea_cycles(mode, reg, size)
    }

    fn exec_movep(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let dreg = ((op >> 9) & 7) as usize;
        let areg = (op & 7) as usize;
        let disp = self.fetch_u16(bus) as i16 as i32 as u32;
        let addr = self.a[areg].wrapping_add(disp);
        match (op >> 6) & 3 {
            0 => {
                // Mem -> Reg.W
                let hi = u32::from(bus.read_u8(addr));
                let lo = u32::from(bus.read_u8(addr.wrapping_add(2)));
                self.d[dreg] = (self.d[dreg] & 0xFFFF_0000) | (hi << 8) | lo;
                16
            }
            1 => {
                // Mem -> Reg.L
                let b0 = u32::from(bus.read_u8(addr));
                let b1 = u32::from(bus.read_u8(addr.wrapping_add(2)));
                let b2 = u32::from(bus.read_u8(addr.wrapping_add(4)));
                let b3 = u32::from(bus.read_u8(addr.wrapping_add(6)));
                self.d[dreg] = (b0 << 24) | (b1 << 16) | (b2 << 8) | b3;
                24
            }
            2 => {
                // Reg -> Mem.W
                let v = self.d[dreg];
                bus.write_u8(addr, (v >> 8) as u8);
                bus.write_u8(addr.wrapping_add(2), v as u8);
                16
            }
            3 => {
                // Reg -> Mem.L
                let v = self.d[dreg];
                bus.write_u8(addr, (v >> 24) as u8);
                bus.write_u8(addr.wrapping_add(2), (v >> 16) as u8);
                bus.write_u8(addr.wrapping_add(4), (v >> 8) as u8);
                bus.write_u8(addr.wrapping_add(6), v as u8);
                24
            }
            _ => unreachable!(),
        }
    }

    fn exec_move(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let size = match (op >> 12) & 3 {
            1 => Size::Byte,
            3 => Size::Word,
            _ => Size::Long,
        };
        let src_mode = ((op >> 3) & 7) as u8;
        let src_reg = (op & 7) as u8;
        let dst_mode = ((op >> 6) & 7) as u8;
        let dst_reg = ((op >> 9) & 7) as u8;

        let src_loc = self.resolve_ea(bus, src_mode, src_reg, size);
        let val = self.read_loc(bus, src_loc, size);
        let dst_loc = self.resolve_ea(bus, dst_mode, dst_reg, size);
        self.write_loc(bus, dst_loc, size, val);
        set_nz_clear_vc(&mut self.sr, val, size);

        4 + Self::ea_cycles(src_mode, src_reg, size) + Self::ea_cycles(dst_mode, dst_reg, size)
    }

    fn exec_movea(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let size = if ((op >> 12) & 3) == 3 {
            Size::Word
        } else {
            Size::Long
        };
        let src_mode = ((op >> 3) & 7) as u8;
        let src_reg = (op & 7) as u8;
        let dst_reg = ((op >> 9) & 7) as usize;

        let src_loc = self.resolve_ea(bus, src_mode, src_reg, size);
        let val = self.read_loc(bus, src_loc, size);
        self.write_loc(bus, EaLocation::AddrReg(dst_reg), size, val);
        // MOVEA never modifies CCR flags.
        4 + Self::ea_cycles(src_mode, src_reg, size)
    }

    fn exec_negx(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        let val = self.read_loc(bus, loc, size);
        let res = subx_with_flags(&mut self.sr, 0, val, size);
        self.write_loc(bus, loc, size, res);
        (if mode == 0 { 4 } else { 8 }) + Self::ea_cycles(mode, reg, size)
    }

    fn exec_clr(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        // MC68000 CLR performs a dummy read before writing 0.
        let _ = self.read_loc(bus, loc, size);
        self.write_loc(bus, loc, size, 0);
        set_nz_clear_vc(&mut self.sr, 0, size);
        (if mode == 0 { 4 } else { 8 }) + Self::ea_cycles(mode, reg, size)
    }

    fn exec_neg(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        let val = self.read_loc(bus, loc, size);
        let res = sub_with_flags(&mut self.sr, 0, val, size, true);
        self.write_loc(bus, loc, size, res);
        (if mode == 0 { 4 } else { 8 }) + Self::ea_cycles(mode, reg, size)
    }

    fn exec_not(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        let val = self.read_loc(bus, loc, size);
        let res = (!val) & size.mask();
        self.write_loc(bus, loc, size, res);
        set_nz_clear_vc(&mut self.sr, res, size);
        (if mode == 0 { 4 } else { 8 }) + Self::ea_cycles(mode, reg, size)
    }

    fn exec_movem(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let mem_to_reg = (op & 0x0400) != 0;
        let is_long = (op & 0x0040) != 0;
        let step: u32 = if is_long { 4 } else { 2 };
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let mask = self.fetch_u16(bus);
        let mut count = 0u32;

        if !mem_to_reg {
            // Reg -> Mem
            if mode == 4 {
                // Predecrement -(An): reversed bit order bit 0 = A7 .. bit 7 = A0, bit 8 = D7 .. bit 15 = D0.
                // On authentic MC68000, if An is in the register list, its initial value is written.
                let r = reg as usize;
                let initial_an = self.a[r];
                let mut addr = initial_an;
                for bit in 0..16 {
                    if (mask & (1 << bit)) != 0 {
                        addr = addr.wrapping_sub(step);
                        let val = if bit < 8 {
                            let areg = 7 - bit;
                            if areg == r {
                                initial_an
                            } else {
                                self.a[areg]
                            }
                        } else {
                            self.d[15 - bit]
                        };
                        if is_long {
                            bus.write_u32_be(addr, val);
                        } else {
                            bus.write_u16_be(addr, val as u16);
                        }
                        count += 1;
                    }
                }
                self.a[r] = addr;
            } else {
                let mut addr = self.resolve_control_addr(bus, mode, reg);
                for bit in 0..16 {
                    if (mask & (1 << bit)) != 0 {
                        let val = if bit < 8 {
                            self.d[bit]
                        } else {
                            self.a[bit - 8]
                        };
                        if is_long {
                            bus.write_u32_be(addr, val);
                        } else {
                            bus.write_u16_be(addr, val as u16);
                        }
                        addr = addr.wrapping_add(step);
                        count += 1;
                    }
                }
            }
            8 + count * (if is_long { 8 } else { 4 })
        } else {
            // Mem -> Reg
            let is_postinc = mode == 3;
            let mut addr = if is_postinc {
                self.a[reg as usize]
            } else {
                self.resolve_control_addr(bus, mode, reg)
            };
            for bit in 0..16 {
                if (mask & (1 << bit)) != 0 {
                    let val = if is_long {
                        bus.read_u32_be(addr)
                    } else {
                        (bus.read_u16_be(addr) as i16 as i32) as u32
                    };
                    if bit < 8 {
                        self.d[bit] = val;
                    } else {
                        self.a[bit - 8] = val;
                    }
                    addr = addr.wrapping_add(step);
                    count += 1;
                }
            }
            if is_postinc {
                // Postincrement An takes final address even if An was in the register list.
                self.a[reg as usize] = addr;
            }
            12 + count * (if is_long { 8 } else { 4 })
        }
    }

    fn exec_quick(&mut self, op: u16, bus: &mut impl M68kBus, is_add: bool) -> u32 {
        let imm_raw = u32::from((op >> 9) & 7);
        let imm = if imm_raw == 0 { 8 } else { imm_raw };
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;

        if mode == 1 {
            // Targeting An always operates on full 32-bit An without modifying flags.
            let r = reg as usize;
            self.a[r] = if is_add {
                self.a[r].wrapping_add(imm)
            } else {
                self.a[r].wrapping_sub(imm)
            };
            return 8;
        }

        let loc = self.resolve_ea(bus, mode, reg, size);
        let dst = self.read_loc(bus, loc, size);
        let res = if is_add {
            add_with_flags(&mut self.sr, dst, imm, size)
        } else {
            sub_with_flags(&mut self.sr, dst, imm, size, true)
        };
        self.write_loc(bus, loc, size, res);
        let base = if mode == 0 {
            if matches!(size, Size::Long) {
                8
            } else {
                4
            }
        } else if matches!(size, Size::Long) {
            12
        } else {
            8
        };
        base + Self::ea_cycles(mode, reg, size)
    }

    fn exec_logic(&mut self, op: u16, bus: &mut impl M68kBus, logic: LogicOp) -> u32 {
        let dreg = ((op >> 9) & 7) as usize;
        let opmode = (op >> 6) & 7;
        let size = Size::from_bits((opmode & 3) as u8);
        let to_mem = (opmode & 4) != 0;
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        let ea_val = self.read_loc(bus, loc, size);
        let dn_val = self.d[dreg] & size.mask();
        let res = match logic {
            LogicOp::And => (dn_val & ea_val) & size.mask(),
            LogicOp::Or => (dn_val | ea_val) & size.mask(),
        };
        set_nz_clear_vc(&mut self.sr, res, size);
        if to_mem {
            self.write_loc(bus, loc, size, res);
            (if matches!(size, Size::Long) { 12 } else { 8 }) + Self::ea_cycles(mode, reg, size)
        } else {
            self.write_loc(bus, EaLocation::DataReg(dreg), size, res);
            (if matches!(size, Size::Long) { 6 } else { 4 }) + Self::ea_cycles(mode, reg, size)
        }
    }

    fn exec_eor(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let dreg = ((op >> 9) & 7) as usize;
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        let dst = self.read_loc(bus, loc, size);
        let src = self.d[dreg] & size.mask();
        let res = (dst ^ src) & size.mask();
        set_nz_clear_vc(&mut self.sr, res, size);
        self.write_loc(bus, loc, size, res);
        let base = if mode == 0 {
            if matches!(size, Size::Long) {
                8
            } else {
                4
            }
        } else if matches!(size, Size::Long) {
            12
        } else {
            8
        };
        base + Self::ea_cycles(mode, reg, size)
    }

    fn exec_add_sub(&mut self, op: u16, bus: &mut impl M68kBus, is_add: bool) -> u32 {
        let dreg = ((op >> 9) & 7) as usize;
        let opmode = (op >> 6) & 7;
        let size = Size::from_bits((opmode & 3) as u8);
        let to_mem = (opmode & 4) != 0;
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        let ea_val = self.read_loc(bus, loc, size);
        let dn_val = self.d[dreg] & size.mask();

        if to_mem {
            let res = if is_add {
                add_with_flags(&mut self.sr, ea_val, dn_val, size)
            } else {
                sub_with_flags(&mut self.sr, ea_val, dn_val, size, true)
            };
            self.write_loc(bus, loc, size, res);
            (if matches!(size, Size::Long) { 12 } else { 8 }) + Self::ea_cycles(mode, reg, size)
        } else {
            let res = if is_add {
                add_with_flags(&mut self.sr, dn_val, ea_val, size)
            } else {
                sub_with_flags(&mut self.sr, dn_val, ea_val, size, true)
            };
            self.write_loc(bus, EaLocation::DataReg(dreg), size, res);
            (if matches!(size, Size::Long) { 6 } else { 4 }) + Self::ea_cycles(mode, reg, size)
        }
    }

    fn exec_adda_suba(&mut self, op: u16, bus: &mut impl M68kBus, is_add: bool) -> u32 {
        let areg = ((op >> 9) & 7) as usize;
        let size = if ((op >> 6) & 7) == 3 {
            Size::Word
        } else {
            Size::Long
        };
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        let raw = self.read_loc(bus, loc, size);
        let src = if matches!(size, Size::Word) {
            (raw as u16 as i16 as i32) as u32
        } else {
            raw
        };
        // ADDA/SUBA never modify CCR flags.
        self.a[areg] = if is_add {
            self.a[areg].wrapping_add(src)
        } else {
            self.a[areg].wrapping_sub(src)
        };
        (if matches!(size, Size::Long) { 6 } else { 8 }) + Self::ea_cycles(mode, reg, size)
    }

    fn exec_addx_subx(&mut self, op: u16, bus: &mut impl M68kBus, is_add: bool) -> u32 {
        let rx = ((op >> 9) & 7) as u8;
        let ry = (op & 7) as u8;
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let is_mem = (op & 0x0008) != 0;

        if is_mem {
            let src_loc = self.resolve_ea(bus, 4, ry, size);
            let src = self.read_loc(bus, src_loc, size);
            let dst_loc = self.resolve_ea(bus, 4, rx, size);
            let dst = self.read_loc(bus, dst_loc, size);
            let res = if is_add {
                addx_with_flags(&mut self.sr, dst, src, size)
            } else {
                subx_with_flags(&mut self.sr, dst, src, size)
            };
            self.write_loc(bus, dst_loc, size, res);
            if matches!(size, Size::Long) {
                30
            } else {
                18
            }
        } else {
            let src = self.d[ry as usize] & size.mask();
            let dst = self.d[rx as usize] & size.mask();
            let res = if is_add {
                addx_with_flags(&mut self.sr, dst, src, size)
            } else {
                subx_with_flags(&mut self.sr, dst, src, size)
            };
            self.write_loc(bus, EaLocation::DataReg(rx as usize), size, res);
            if matches!(size, Size::Long) {
                8
            } else {
                4
            }
        }
    }

    fn exec_cmp(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let dreg = ((op >> 9) & 7) as usize;
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        let src = self.read_loc(bus, loc, size);
        let dst = self.d[dreg] & size.mask();
        let _ = sub_with_flags(&mut self.sr, dst, src, size, false);
        (if matches!(size, Size::Long) { 6 } else { 4 }) + Self::ea_cycles(mode, reg, size)
    }

    fn exec_cmpa(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let areg = ((op >> 9) & 7) as usize;
        let size = if ((op >> 6) & 7) == 3 {
            Size::Word
        } else {
            Size::Long
        };
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, size);
        let raw = self.read_loc(bus, loc, size);
        let src = if matches!(size, Size::Word) {
            (raw as u16 as i16 as i32) as u32
        } else {
            raw
        };
        let _ = sub_with_flags(&mut self.sr, self.a[areg], src, Size::Long, false);
        6 + Self::ea_cycles(mode, reg, size)
    }

    fn exec_cmpm(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let ax = ((op >> 9) & 7) as u8;
        let ay = (op & 7) as u8;
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let src_loc = self.resolve_ea(bus, 3, ay, size);
        let src = self.read_loc(bus, src_loc, size);
        let dst_loc = self.resolve_ea(bus, 3, ax, size);
        let dst = self.read_loc(bus, dst_loc, size);
        let _ = sub_with_flags(&mut self.sr, dst, src, size, false);
        if matches!(size, Size::Long) {
            20
        } else {
            12
        }
    }

    fn exec_shift_reg(&mut self, op: u16) -> u32 {
        let size = Size::from_bits(((op >> 6) & 3) as u8);
        let left = (op & 0x0100) != 0;
        let by_reg = (op & 0x0020) != 0;
        let kind = ((op >> 3) & 3) as u8;
        let dst_reg = (op & 7) as usize;
        let count_field = ((op >> 9) & 7) as usize;
        let count = if by_reg {
            self.d[count_field] & 63
        } else if count_field == 0 {
            8
        } else {
            count_field as u32
        };

        let val = self.d[dst_reg] & size.mask();
        let res = self.perform_shift(val, size, kind, left, count);
        let mask = size.mask();
        self.d[dst_reg] = (self.d[dst_reg] & !mask) | (res & mask);
        (if matches!(size, Size::Long) { 8 } else { 6 }) + 2 * count
    }

    fn exec_shift_mem(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let left = (op & 0x0100) != 0;
        let kind = ((op >> 9) & 3) as u8;
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, Size::Word);
        let val = self.read_loc(bus, loc, Size::Word);
        let res = self.perform_shift(val, Size::Word, kind, left, 1);
        self.write_loc(bus, loc, Size::Word, res);
        8 + Self::ea_cycles(mode, reg, Size::Word)
    }

    fn perform_shift(&mut self, val: u32, size: Size, kind: u8, left: bool, count: u32) -> u32 {
        let mask = size.mask();
        let msb = size.msb();
        let bits = size.bits();
        let mut v = val & mask;
        let old_x = (self.sr & FLAG_X) != 0;

        if count == 0 {
            self.sr &= !(FLAG_N | FLAG_Z | FLAG_V | FLAG_C);
            if v == 0 {
                self.sr |= FLAG_Z;
            }
            if (v & msb) != 0 {
                self.sr |= FLAG_N;
            }
            // ROXL/ROXR copy X into C when count == 0; all other shifts clear C.
            if kind == 2 && old_x {
                self.sr |= FLAG_C;
            }
            return v;
        }

        let mut carry = false;
        let mut overflow = false;
        let mut x_bit = old_x;

        match (kind, left) {
            // ASL
            (0, true) => {
                for _ in 0..count {
                    let prev_sign = (v & msb) != 0;
                    carry = prev_sign;
                    v = (v << 1) & mask;
                    let new_sign = (v & msb) != 0;
                    if prev_sign != new_sign {
                        overflow = true;
                    }
                }
                x_bit = carry;
            }
            // ASR
            (0, false) => {
                let sign = v & msb;
                for _ in 0..count {
                    carry = (v & 1) != 0;
                    v = (v >> 1) | sign;
                }
                x_bit = carry;
            }
            // LSL
            (1, true) => {
                for _ in 0..count {
                    carry = (v & msb) != 0;
                    v = (v << 1) & mask;
                }
                x_bit = carry;
            }
            // LSR
            (1, false) => {
                for _ in 0..count {
                    carry = (v & 1) != 0;
                    v >>= 1;
                }
                x_bit = carry;
            }
            // ROXL
            (2, true) => {
                for _ in 0..count {
                    let out = (v & msb) != 0;
                    v = ((v << 1) & mask) | u32::from(x_bit);
                    x_bit = out;
                    carry = out;
                }
            }
            // ROXR
            (2, false) => {
                for _ in 0..count {
                    let out = (v & 1) != 0;
                    v = (v >> 1) | if x_bit { msb } else { 0 };
                    x_bit = out;
                    carry = out;
                }
            }
            // ROL (preserves X)
            (3, true) => {
                let rot = count % bits;
                for _ in 0..count {
                    carry = (v & msb) != 0;
                    v = ((v << 1) & mask) | u32::from(carry);
                }
                let _ = rot;
            }
            // ROR (preserves X)
            (3, false) => {
                for _ in 0..count {
                    carry = (v & 1) != 0;
                    v = (v >> 1) | if carry { msb } else { 0 };
                }
            }
            _ => unreachable!(),
        }

        self.sr &= !(FLAG_N | FLAG_Z | FLAG_V | FLAG_C);
        if kind != 3 {
            self.sr &= !FLAG_X;
            if x_bit {
                self.sr |= FLAG_X;
            }
        }
        if (v & msb) != 0 {
            self.sr |= FLAG_N;
        }
        if v == 0 {
            self.sr |= FLAG_Z;
        }
        if overflow {
            self.sr |= FLAG_V;
        }
        if carry {
            self.sr |= FLAG_C;
        }
        v
    }
}

enum ImmAlu {
    Or,
    And,
    Sub,
    Add,
    Eor,
    Cmp,
}

enum LogicOp {
    And,
    Or,
}
