//! Motorola 68000 all 14 Effective Addressing (EA) modes.

use super::{M68k, M68kBus, Size};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EaLocation {
    DataReg(usize),
    AddrReg(usize),
    Memory(u32),
    Immediate(u32),
}

impl M68k {
    /// Reads brief extension word `(d8, base, Xn)` and returns `base + d8 + index`.
    pub(crate) fn compute_indexed_ea(&mut self, bus: &mut impl M68kBus, base: u32) -> u32 {
        let ext = self.fetch_u16(bus);
        let is_addr = (ext & 0x8000) != 0;
        let idx_reg = ((ext >> 12) & 7) as usize;
        let is_long = (ext & 0x0800) != 0;
        let disp = ((ext & 0x00FF) as u8) as i8 as i32;
        let raw_idx = if is_addr {
            self.a[idx_reg]
        } else {
            self.d[idx_reg]
        };
        let idx_val = if is_long {
            raw_idx as i32
        } else {
            (raw_idx as u16 as i16) as i32
        };
        base.wrapping_add(disp as u32).wrapping_add(idx_val as u32)
    }

    /// Resolves any of the 14 Motorola 68000 addressing modes (consuming extension words & applying predec/postinc).
    pub(crate) fn resolve_ea(
        &mut self,
        bus: &mut impl M68kBus,
        mode: u8,
        reg: u8,
        size: Size,
    ) -> EaLocation {
        let r = (reg & 7) as usize;
        match mode & 7 {
            0 => EaLocation::DataReg(r),
            1 => EaLocation::AddrReg(r),
            2 => EaLocation::Memory(self.a[r]),
            3 => {
                let addr = self.a[r];
                let step = size.addr_step(r);
                self.a[r] = addr.wrapping_add(step);
                EaLocation::Memory(addr)
            }
            4 => {
                let step = size.addr_step(r);
                self.a[r] = self.a[r].wrapping_sub(step);
                EaLocation::Memory(self.a[r])
            }
            5 => {
                let disp = self.fetch_u16(bus) as i16 as i32 as u32;
                EaLocation::Memory(self.a[r].wrapping_add(disp))
            }
            6 => {
                let base = self.a[r];
                let addr = self.compute_indexed_ea(bus, base);
                EaLocation::Memory(addr)
            }
            7 => match r {
                0 => {
                    let addr = self.fetch_u16(bus) as i16 as i32 as u32;
                    EaLocation::Memory(addr)
                }
                1 => {
                    let addr = self.fetch_u32(bus);
                    EaLocation::Memory(addr)
                }
                2 => {
                    let ext_pc = self.pc;
                    let disp = self.fetch_u16(bus) as i16 as i32 as u32;
                    EaLocation::Memory(ext_pc.wrapping_add(disp))
                }
                3 => {
                    let ext_pc = self.pc;
                    let addr = self.compute_indexed_ea(bus, ext_pc);
                    EaLocation::Memory(addr)
                }
                4 => {
                    let imm = match size {
                        Size::Byte => u32::from(self.fetch_u16(bus) & 0x00FF),
                        Size::Word => u32::from(self.fetch_u16(bus)),
                        Size::Long => self.fetch_u32(bus),
                    };
                    EaLocation::Immediate(imm)
                }
                _ => EaLocation::Memory(0),
            },
            _ => unreachable!(),
        }
    }

    /// Resolves control addressing modes (modes 2, 5, 6, 7:0..3) returning the effective address.
    pub(crate) fn resolve_control_addr(
        &mut self,
        bus: &mut impl M68kBus,
        mode: u8,
        reg: u8,
    ) -> u32 {
        match self.resolve_ea(bus, mode, reg, Size::Long) {
            EaLocation::Memory(addr) => addr,
            _ => 0,
        }
    }

    pub(crate) fn read_loc(&self, bus: &mut impl M68kBus, loc: EaLocation, size: Size) -> u32 {
        match loc {
            EaLocation::DataReg(r) => self.d[r] & size.mask(),
            EaLocation::AddrReg(r) => self.a[r] & size.mask(),
            EaLocation::Memory(addr) => match size {
                Size::Byte => u32::from(bus.read_u8(addr)),
                Size::Word => u32::from(bus.read_u16_be(addr)),
                Size::Long => bus.read_u32_be(addr),
            },
            EaLocation::Immediate(v) => v & size.mask(),
        }
    }

    pub(crate) fn write_loc(
        &mut self,
        bus: &mut impl M68kBus,
        loc: EaLocation,
        size: Size,
        val: u32,
    ) {
        match loc {
            EaLocation::DataReg(r) => {
                let mask = size.mask();
                self.d[r] = (self.d[r] & !mask) | (val & mask);
            }
            EaLocation::AddrReg(r) => {
                // Word writes to An always sign-extend to 32 bits.
                self.a[r] = match size {
                    Size::Word => (val as u16 as i16 as i32) as u32,
                    Size::Long | Size::Byte => val,
                };
            }
            EaLocation::Memory(addr) => match size {
                Size::Byte => bus.write_u8(addr, val as u8),
                Size::Word => bus.write_u16_be(addr, val as u16),
                Size::Long => bus.write_u32_be(addr, val),
            },
            EaLocation::Immediate(_) => {}
        }
    }

    pub(crate) fn ea_cycles(mode: u8, reg: u8, size: Size) -> u32 {
        let is_long = matches!(size, Size::Long);
        match mode & 7 {
            0 | 1 => 0,
            2 | 3 => {
                if is_long {
                    8
                } else {
                    4
                }
            }
            4 => {
                if is_long {
                    10
                } else {
                    6
                }
            }
            5 => {
                if is_long {
                    12
                } else {
                    8
                }
            }
            6 => {
                if is_long {
                    14
                } else {
                    10
                }
            }
            7 => match reg & 7 {
                0 => {
                    if is_long {
                        12
                    } else {
                        8
                    }
                }
                1 => {
                    if is_long {
                        16
                    } else {
                        12
                    }
                }
                2 => {
                    if is_long {
                        12
                    } else {
                        8
                    }
                }
                3 => {
                    if is_long {
                        14
                    } else {
                        10
                    }
                }
                4 => {
                    if is_long {
                        8
                    } else {
                        4
                    }
                }
                _ => 0,
            },
            _ => 0,
        }
    }
}
