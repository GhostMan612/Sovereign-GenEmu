//! Motorola 68000 exception vectoring, autovector IRQs, privileged ops, CHK, TRAP, and TAS.

use super::ea::EaLocation;
use super::flags::{set_nz_clear_vc, FLAG_C, FLAG_N, FLAG_S, FLAG_T, FLAG_V};
use super::{M68k, M68kBus, Size};

pub const VEC_ILLEGAL: u8 = 4;
pub const VEC_DIV_ZERO: u8 = 5;
pub const VEC_CHK: u8 = 6;
pub const VEC_TRAPV: u8 = 7;
pub const VEC_PRIVILEGE: u8 = 8;
pub const VEC_TRACE: u8 = 9;
pub const VEC_LINE_A: u8 = 10;
pub const VEC_LINE_F: u8 = 11;

impl M68k {
    /// Standard Group 1/2 exception frame: pushes `pc_to_push` (32b) then `old_sr` (16b) onto SSP,
    /// sets `S=1, T=0`, and vectors through `vector * 4`.
    pub fn raise_exception(&mut self, vector: u8, pc_to_push: u32, bus: &mut impl M68kBus) -> u32 {
        let old_sr = self.sr;
        self.stopped = false;
        self.set_sr((old_sr | FLAG_S) & !FLAG_T);
        self.push_u32(bus, pc_to_push);
        self.push_u16(bus, old_sr);
        self.pc = bus.read_u32_be(u32::from(vector) * 4);
        self.sync_stack_mirrors();
        34
    }

    /// Checks `pending_irq` against `SR` IPL mask (bits 10..8). If serviced, vectors to
    /// autovector `24 + level`, sets `S=1, T=0, IPL=level`, clears `pending_irq`, and returns `Some(44)`.
    pub fn service_pending_irq(&mut self, bus: &mut impl M68kBus) -> Option<u32> {
        let level = self.pending_irq & 7;
        if level == 0 {
            return None;
        }
        let current_ipl = ((self.sr >> 8) & 7) as u8;
        if level != 7 && level <= current_ipl {
            return None;
        }

        let old_sr = self.sr;
        self.stopped = false;
        self.pending_irq = 0;
        let new_sr = ((old_sr & !0x8700) | FLAG_S) | (u16::from(level) << 8);
        self.set_sr(new_sr);
        self.push_u32(bus, self.pc);
        self.push_u16(bus, old_sr);
        self.pc = bus.read_u32_be((24 + u32::from(level)) * 4);
        self.sync_stack_mirrors();
        Some(44)
    }

    /// Returns `Some(cycles)` if privilege violation was raised (caller should abort instruction).
    #[inline]
    pub(crate) fn check_supervisor(
        &mut self,
        opcode_pc: u32,
        bus: &mut impl M68kBus,
    ) -> Option<u32> {
        if self.is_supervisor() {
            None
        } else {
            self.pc = opcode_pc;
            Some(self.raise_exception(VEC_PRIVILEGE, opcode_pc, bus))
        }
    }

    /// Returns `(cycles, trapped)`.
    pub(crate) fn exec_chk(&mut self, op: u16, bus: &mut impl M68kBus) -> (u32, bool) {
        let dreg = ((op >> 9) & 7) as usize;
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, Size::Word);
        let bound = (self.read_loc(bus, loc, Size::Word) as u16) as i16;
        let val = (self.d[dreg] as u16) as i16;
        let ea_c = Self::ea_cycles(mode, reg, Size::Word);

        self.sr &= !(FLAG_V | FLAG_C);
        if val < 0 {
            self.sr |= FLAG_N;
            let exc_c = self.raise_exception(VEC_CHK, self.pc, bus);
            (exc_c + ea_c + 6, true)
        } else if val > bound {
            self.sr &= !FLAG_N;
            let exc_c = self.raise_exception(VEC_CHK, self.pc, bus);
            (exc_c + ea_c + 6, true)
        } else {
            (10 + ea_c, false)
        }
    }

    pub(crate) fn exec_tas(&mut self, op: u16, bus: &mut impl M68kBus) -> u32 {
        let mode = ((op >> 3) & 7) as u8;
        let reg = (op & 7) as u8;
        let loc = self.resolve_ea(bus, mode, reg, Size::Byte);
        let val = self.read_loc(bus, loc, Size::Byte);
        set_nz_clear_vc(&mut self.sr, val, Size::Byte);
        let updated = val | 0x80;
        match loc {
            EaLocation::DataReg(_) => {
                // Register TAS always sets bit 7, even on Genesis hardware.
                self.write_loc(bus, loc, Size::Byte, updated);
                4
            }
            EaLocation::Memory(_) => {
                // Genesis bus arbiter blocks the RMW writeback cycle when quirk is enabled.
                if !self.genesis_tas_quirk {
                    self.write_loc(bus, loc, Size::Byte, updated);
                }
                14 + Self::ea_cycles(mode, reg, Size::Byte)
            }
            _ => 4,
        }
    }
}
