//! Motorola 68000 24-bit memory bus (Banked SSF2 ROM, Battery SRAM, Work RAM, Z80, PSG, YM2612, I/O, VDP).

use crate::audio::psg::Psg;
use crate::audio::ym2612::Ym2612;
use crate::input::ControllerPort;
use crate::rom::{Region, RomHeader, SramMode};
use crate::vdp::dma::DmaTrigger;
use crate::vdp::Vdp;

pub const WORK_RAM_BYTES: usize = 64 * 1024;
pub const Z80_RAM_BYTES: usize = 8 * 1024;
pub const MAX_SRAM_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct MemoryBus {
    rom: Vec<u8>,
    work_ram: Vec<u8>,
    z80_ram: Vec<u8>,
    sram: Vec<u8>,
    pub sram_enabled: bool,
    pub sram_mode: SramMode,
    pub sram_start: u32,
    pub sram_end: u32,
    pub sram_ctrl: u8,
    pub sram_dirty: bool,
    pub ssf2_banks: [u8; 8],
    pub region: Region,
    pub ports: [ControllerPort; 2],
    pub exp_data: u8,
    pub exp_ctrl: u8,
    pub io_serial: [u8; 9],
    pub vdp: Vdp,
    pub psg: Psg,
    pub ym2612: Ym2612,
    pub z80_bus_req: bool,
    pub z80_in_reset: bool,
    pub z80_reset_pending: bool,
    pub z80_bank: u32,
}

impl Default for MemoryBus {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryBus {
    pub fn new() -> Self {
        Self {
            rom: Vec::new(),
            work_ram: vec![0u8; WORK_RAM_BYTES],
            z80_ram: vec![0u8; Z80_RAM_BYTES],
            sram: Vec::new(),
            sram_enabled: false,
            sram_mode: SramMode::OddOnly,
            sram_start: 0x20_0000,
            sram_end: 0x20_FFFF,
            sram_ctrl: 0,
            sram_dirty: false,
            ssf2_banks: [0, 1, 2, 3, 4, 5, 6, 7],
            region: Region::NtscU,
            ports: [ControllerPort::default(); 2],
            exp_data: 0x7F,
            exp_ctrl: 0x00,
            io_serial: [0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00],
            vdp: Vdp::new(),
            psg: Psg::new(),
            ym2612: Ym2612::new(),
            z80_bus_req: false,
            z80_in_reset: true,
            z80_reset_pending: false,
            z80_bank: 0,
        }
    }

    pub fn load_rom(&mut self, rom_bytes: &[u8]) {
        self.rom.clear();
        self.rom.extend_from_slice(rom_bytes);
        if !self.rom.len().is_multiple_of(2) {
            self.rom.push(0);
        }
        self.ssf2_banks = [0, 1, 2, 3, 4, 5, 6, 7];
        self.sram_ctrl = 0;
        self.sram_dirty = false;
        self.clear_ram();
    }

    pub fn configure_cartridge(&mut self, hdr: &RomHeader) {
        self.region = hdr.region;
        self.sram_enabled = hdr.sram_enabled;
        self.sram_mode = hdr.sram_mode;
        self.sram_ctrl = 0;
        self.sram_dirty = false;
        self.ssf2_banks = [0, 1, 2, 3, 4, 5, 6, 7];

        let start24 = hdr.sram_start & 0x00FF_FFFF;
        let end24 = hdr.sram_end & 0x00FF_FFFF;
        if hdr.sram_enabled && end24 >= start24 && start24 >= 0x20_0000 {
            self.sram_start = start24;
            self.sram_end = end24;
            let span = (end24 - start24).saturating_add(1) as usize;
            let alloc = match hdr.sram_mode {
                SramMode::Word16 => span,
                SramMode::EvenOnly | SramMode::OddOnly => span.div_ceil(2),
            }
            .clamp(1, MAX_SRAM_BYTES);
            self.sram = vec![0u8; alloc];
        } else {
            self.sram_enabled = false;
            self.sram_start = 0x20_0000;
            self.sram_end = 0x20_FFFF;
            self.sram.clear();
        }
    }

    pub fn clear_ram(&mut self) {
        self.work_ram.fill(0);
        self.z80_ram.fill(0);
        self.ports[0].reset();
        self.ports[1].reset();
        self.exp_data = 0x7F;
        self.exp_ctrl = 0x00;
        self.io_serial = [0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00];
        self.psg.reset();
        self.ym2612.reset();
        self.z80_bus_req = false;
        self.z80_in_reset = true;
        self.z80_reset_pending = true;
        self.z80_bank = 0;
        self.sram_ctrl = 0;
        self.ssf2_banks = [0, 1, 2, 3, 4, 5, 6, 7];
    }

    #[inline]
    fn is_sram_active_at(&self, addr24: u32) -> bool {
        if !(0x20_0000..=0x3F_FFFF).contains(&addr24) {
            return false;
        }
        let mapped =
            (self.sram_ctrl & 1) != 0 || (self.sram_enabled && self.rom.len() <= 0x20_0000);
        if !mapped || self.sram.is_empty() {
            return false;
        }
        addr24 >= self.sram_start && addr24 <= self.sram_end
    }

    #[inline]
    fn sram_offset(&self, addr24: u32) -> Option<usize> {
        let rel = (addr24 - self.sram_start) as usize;
        let idx = match self.sram_mode {
            SramMode::Word16 => rel,
            SramMode::OddOnly => {
                if (addr24 & 1) == 1 {
                    rel >> 1
                } else {
                    return None;
                }
            }
            SramMode::EvenOnly => {
                if (addr24 & 1) == 0 {
                    rel >> 1
                } else {
                    return None;
                }
            }
        };
        if idx < self.sram.len() {
            Some(idx)
        } else {
            None
        }
    }

    #[inline]
    fn read_banked_rom_byte(rom: &[u8], banks: &[u8; 8], addr24: u32) -> u8 {
        let slot = ((addr24 >> 19) & 7) as usize;
        let phys = (usize::from(banks[slot]) << 19) | ((addr24 as usize) & 0x7_FFFF);
        rom.get(phys).copied().unwrap_or(0xFF)
    }

    #[inline]
    pub fn z80_bus_granted(&self) -> bool {
        self.z80_bus_req && !self.z80_in_reset
    }

    #[inline]
    pub fn z80_can_run(&self) -> bool {
        !self.z80_bus_req && !self.z80_in_reset
    }

    #[inline]
    pub fn version_register(&self) -> u8 {
        match self.region {
            Region::NtscJ => 0x20,
            Region::NtscU => 0xA0,
            Region::Pal => 0xE0,
        }
    }

    fn read_io_byte(&self, addr24: u32) -> u8 {
        match (addr24 & 0x1E) | 1 {
            0x01 => self.version_register(),
            0x03 => self.ports[0].read_data(),
            0x05 => self.ports[1].read_data(),
            0x07 => (self.exp_data & self.exp_ctrl) | (0x7F & !self.exp_ctrl),
            0x09 => self.ports[0].ctrl,
            0x0B => self.ports[1].ctrl,
            0x0D => self.exp_ctrl,
            odd @ 0x0F..=0x1F => {
                let idx = ((odd - 0x0F) >> 1) as usize;
                self.io_serial.get(idx).copied().unwrap_or(0xFF)
            }
            _ => 0xFF,
        }
    }

    fn write_io_byte(&mut self, addr24: u32, value: u8) {
        if (addr24 & 1) == 0 {
            return;
        }
        match addr24 & 0x1F {
            0x03 => self.ports[0].write_data(value),
            0x05 => self.ports[1].write_data(value),
            0x07 => self.exp_data = value,
            0x09 => self.ports[0].write_ctrl(value),
            0x0B => self.ports[1].write_ctrl(value),
            0x0D => self.exp_ctrl = value,
            odd @ 0x0F..=0x1F => {
                let idx = ((odd - 0x0F) >> 1) as usize;
                if let Some(slot) = self.io_serial.get_mut(idx) {
                    *slot = value;
                }
            }
            _ => {}
        }
    }

    pub fn z80_read(&mut self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x3FFF => self.z80_ram[usize::from(addr & 0x1FFF)],
            0x4000..=0x5FFF => self.ym2612.read_status(),
            0x8000..=0xFFFF => {
                let addr68k = (self.z80_bank << 15) | u32::from(addr & 0x7FFF);
                if addr68k >= 0xE0_0000 {
                    0xFF
                } else {
                    self.read_u8(addr68k)
                }
            }
            _ => 0xFF,
        }
    }

    pub fn z80_write(&mut self, addr: u16, val: u8) {
        match addr {
            0x0000..=0x3FFF => self.z80_ram[usize::from(addr & 0x1FFF)] = val,
            0x4000..=0x5FFF => self.ym2612.write_port((addr & 3) as u8, val),
            0x6000..=0x60FF => {
                self.z80_bank = ((self.z80_bank >> 1) | (u32::from(val & 1) << 8)) & 0x1FF;
            }
            0x7F11 => self.psg.write(val),
            0x8000..=0xFFFF => {
                let addr68k = (self.z80_bank << 15) | u32::from(addr & 0x7FFF);
                if addr68k < 0xE0_0000 {
                    self.write_u8(addr68k, val);
                }
            }
            _ => {}
        }
    }

    #[inline]
    fn is_vdp_addr(addr24: u32) -> bool {
        (addr24 & 0xE7_00E0) == 0xC0_0000
    }

    fn read_dma_u16(rom: &[u8], banks: &[u8; 8], work_ram: &[u8], addr: u32) -> u16 {
        let addr24 = addr & 0x00FF_FFFF;
        match addr24 {
            0x00_0000..=0x3F_FFFF => {
                let hi = Self::read_banked_rom_byte(rom, banks, addr24);
                let lo = Self::read_banked_rom_byte(rom, banks, addr24.wrapping_add(1) & 0x3F_FFFF);
                u16::from_be_bytes([hi, lo])
            }
            0xE0_0000..=0xFF_FFFF => {
                let a0 = (addr24 & 0xFFFF) as usize;
                let a1 = (addr24.wrapping_add(1) & 0xFFFF) as usize;
                u16::from_be_bytes([work_ram[a0], work_ram[a1]])
            }
            _ => 0xFFFF,
        }
    }

    fn write_vdp_control(&mut self, word: u16) {
        if self.vdp.write_control(word) == DmaTrigger::From68k {
            let rom = &self.rom;
            let banks = &self.ssf2_banks;
            let work_ram = &self.work_ram;
            self.vdp
                .execute_dma_68k(|addr| Self::read_dma_u16(rom, banks, work_ram, addr));
        }
    }

    pub fn read_u8(&mut self, addr: u32) -> u8 {
        let addr24 = addr & 0x00FF_FFFF;
        if Self::is_vdp_addr(addr24) {
            let word = self.read_vdp_u16(addr24 & !1);
            return if (addr24 & 1) == 0 {
                (word >> 8) as u8
            } else {
                word as u8
            };
        }
        match addr24 {
            0x00_0000..=0x3F_FFFF => {
                if self.is_sram_active_at(addr24) {
                    if let Some(off) = self.sram_offset(addr24) {
                        return self.sram[off];
                    }
                    return 0xFF;
                }
                Self::read_banked_rom_byte(&self.rom, &self.ssf2_banks, addr24)
            }
            0xA0_0000..=0xA0_3FFF => {
                if self.z80_bus_granted() {
                    self.z80_ram[(addr24 & 0x1FFF) as usize]
                } else {
                    0xFF
                }
            }
            0xA0_4000..=0xA0_5FFF => {
                if self.z80_bus_granted() {
                    self.ym2612.read_status()
                } else {
                    0xFF
                }
            }
            0xA1_0000..=0xA1_001F => self.read_io_byte(addr24),
            0xA1_1100 => u8::from(!self.z80_bus_granted()),
            0xA1_1101 => 0x00,
            0xE0_0000..=0xFF_FFFF => self.work_ram[(addr24 & 0xFFFF) as usize],
            _ => 0xFF,
        }
    }

    pub fn write_u8(&mut self, addr: u32, value: u8) {
        let addr24 = addr & 0x00FF_FFFF;
        if Self::is_vdp_addr(addr24) {
            let port = addr24 & 0x1F;
            let dup = u16::from_be_bytes([value, value]);
            match port {
                0x00..=0x03 => self.vdp.write_data(dup),
                0x04..=0x07 => self.write_vdp_control(dup),
                0x11 | 0x13 | 0x15 | 0x17 => self.psg.write(value),
                _ => {}
            }
            return;
        }
        match addr24 {
            0x20_0000..=0x3F_FFFF => {
                if self.is_sram_active_at(addr24) && (self.sram_ctrl & 2) == 0 {
                    if let Some(off) = self.sram_offset(addr24) {
                        self.sram[off] = value;
                        self.sram_dirty = true;
                    }
                }
            }
            0xA0_0000..=0xA0_3FFF => {
                if self.z80_bus_granted() {
                    self.z80_ram[(addr24 & 0x1FFF) as usize] = value;
                }
            }
            0xA0_4000..=0xA0_5FFF => {
                if self.z80_bus_granted() {
                    self.ym2612.write_port((addr24 & 3) as u8, value);
                }
            }
            0xA1_0000..=0xA1_001F => self.write_io_byte(addr24, value),
            0xA1_1100 => {
                self.z80_bus_req = (value & 1) != 0;
            }
            0xA1_1200 => {
                let hold_reset = (value & 1) == 0;
                self.z80_in_reset = hold_reset;
                if hold_reset {
                    self.z80_reset_pending = true;
                    self.ym2612.reset();
                }
            }
            // Battery SRAM control register (bit 0 = map SRAM, bit 1 = write protect)
            0xA1_30F1 => {
                self.sram_ctrl = value & 0x03;
                if (self.sram_ctrl & 1) != 0 && self.sram.is_empty() {
                    self.sram = vec![0u8; MAX_SRAM_BYTES];
                }
            }
            // SSF2 512 KB bank registers (`0xA130F3..=0xA130FF`, odd addresses, Bank 0 fixed!)
            0xA1_30F3..=0xA1_30FF if (addr24 & 1) == 1 => {
                let bank_idx = ((addr24 - 0xA1_30F1) >> 1) as usize;
                if (1..8).contains(&bank_idx) {
                    self.ssf2_banks[bank_idx] = value & 0x3F;
                }
            }
            0xE0_0000..=0xFF_FFFF => self.work_ram[(addr24 & 0xFFFF) as usize] = value,
            _ => {}
        }
    }

    fn read_vdp_u16(&mut self, addr24: u32) -> u16 {
        match addr24 & 0x1E {
            0x00 | 0x02 => self.vdp.read_data(),
            0x04 | 0x06 => self.vdp.read_status(),
            0x08 | 0x0A | 0x0C | 0x0E => self.vdp.read_hv_counter(),
            _ => 0xFFFF,
        }
    }

    pub fn read_u16_be(&mut self, addr: u32) -> u16 {
        let addr24 = addr & 0x00FF_FFFF;
        if Self::is_vdp_addr(addr24) {
            return self.read_vdp_u16(addr24);
        }
        let hi = self.read_u8(addr24);
        let lo = self.read_u8(addr24.wrapping_add(1));
        u16::from_be_bytes([hi, lo])
    }

    pub fn write_u16_be(&mut self, addr: u32, value: u16) {
        let addr24 = addr & 0x00FF_FFFF;
        if Self::is_vdp_addr(addr24) {
            match addr24 & 0x1E {
                0x00 | 0x02 => self.vdp.write_data(value),
                0x04 | 0x06 => self.write_vdp_control(value),
                0x10 | 0x12 | 0x14 | 0x16 => self.psg.write(value as u8),
                _ => {}
            }
            return;
        }
        let [hi, lo] = value.to_be_bytes();
        self.write_u8(addr24, hi);
        self.write_u8(addr24.wrapping_add(1), lo);
    }

    pub fn read_u32_be(&mut self, addr: u32) -> u32 {
        let hi = u32::from(self.read_u16_be(addr));
        let lo = u32::from(self.read_u16_be(addr.wrapping_add(2)));
        (hi << 16) | lo
    }

    pub fn write_u32_be(&mut self, addr: u32, value: u32) {
        self.write_u16_be(addr, (value >> 16) as u16);
        self.write_u16_be(addr.wrapping_add(2), value as u16);
    }

    pub fn work_ram(&self) -> &[u8] {
        &self.work_ram
    }

    pub fn restore_work_ram(&mut self, data: &[u8]) {
        if data.len() == WORK_RAM_BYTES {
            self.work_ram.copy_from_slice(data);
        }
    }

    pub fn z80_ram(&self) -> &[u8] {
        &self.z80_ram
    }

    pub fn restore_z80_ram(&mut self, data: &[u8]) {
        if data.len() == Z80_RAM_BYTES {
            self.z80_ram.copy_from_slice(data);
        }
    }

    pub fn sram(&self) -> &[u8] {
        &self.sram
    }

    pub fn load_sram(&mut self, data: &[u8]) {
        if self.sram.is_empty() && !data.is_empty() {
            self.sram = vec![0u8; data.len().min(MAX_SRAM_BYTES)];
        }
        let n = self.sram.len().min(data.len());
        self.sram[..n].copy_from_slice(&data[..n]);
        self.sram_dirty = false;
    }

    pub fn restore_sram_snapshot(&mut self, data: Vec<u8>) {
        self.sram = data;
    }

    pub fn take_sram_if_dirty(&mut self) -> Option<Vec<u8>> {
        if self.sram_dirty {
            self.sram_dirty = false;
            Some(self.sram.clone())
        } else {
            None
        }
    }
}
