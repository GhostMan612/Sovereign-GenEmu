//! Motorola 68000 24-bit memory bus (ROM, Work RAM, Z80 RAM, I/O ports, and YM7101 VDP).

use crate::input::ControllerPort;
use crate::rom::Region;
use crate::vdp::dma::DmaTrigger;
use crate::vdp::Vdp;

pub const WORK_RAM_BYTES: usize = 64 * 1024;
pub const Z80_RAM_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone)]
pub struct MemoryBus {
    rom: Vec<u8>,
    work_ram: Vec<u8>,
    z80_ram: Vec<u8>,
    pub region: Region,
    pub ports: [ControllerPort; 2],
    pub exp_data: u8,
    pub exp_ctrl: u8,
    pub io_serial: [u8; 9],
    pub vdp: Vdp,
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
            region: Region::NtscU,
            ports: [ControllerPort::default(); 2],
            exp_data: 0x7F,
            exp_ctrl: 0x00,
            io_serial: [0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00],
            vdp: Vdp::new(),
        }
    }

    pub fn load_rom(&mut self, rom_bytes: &[u8]) {
        self.rom.clear();
        self.rom.extend_from_slice(rom_bytes);
        if !self.rom.len().is_multiple_of(2) {
            self.rom.push(0);
        }
        self.clear_ram();
    }

    pub fn clear_ram(&mut self) {
        self.work_ram.fill(0);
        self.z80_ram.fill(0);
        self.ports[0].reset();
        self.ports[1].reset();
        self.exp_data = 0x7F;
        self.exp_ctrl = 0x00;
        self.io_serial = [0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00];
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

    #[inline]
    fn is_vdp_addr(addr24: u32) -> bool {
        (addr24 & 0xE7_00E0) == 0xC0_0000
    }

    fn read_dma_u16(rom: &[u8], work_ram: &[u8], addr: u32) -> u16 {
        let addr24 = addr & 0x00FF_FFFF;
        match addr24 {
            0x00_0000..=0x3F_FFFF => {
                let hi = rom.get(addr24 as usize).copied().unwrap_or(0xFF);
                let lo = rom.get((addr24 + 1) as usize).copied().unwrap_or(0xFF);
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
            let work_ram = &self.work_ram;
            self.vdp
                .execute_dma_68k(|addr| Self::read_dma_u16(rom, work_ram, addr));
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
            0x00_0000..=0x3F_FFFF => self.rom.get(addr24 as usize).copied().unwrap_or(0xFF),
            0xA0_0000..=0xA0_1FFF => self.z80_ram[(addr24 & 0x1FFF) as usize],
            0xA1_0000..=0xA1_001F => self.read_io_byte(addr24),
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
                _ => {}
            }
            return;
        }
        match addr24 {
            0xA0_0000..=0xA0_1FFF => self.z80_ram[(addr24 & 0x1FFF) as usize] = value,
            0xA1_0000..=0xA1_001F => self.write_io_byte(addr24, value),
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
}
