//! Motorola 68000 24-bit memory bus skeleton (ROM, Work RAM, Z80/VDP/IO windows).

pub const WORK_RAM_BYTES: usize = 64 * 1024;
pub const Z80_RAM_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone)]
pub struct MemoryBus {
    rom: Vec<u8>,
    work_ram: Vec<u8>,
    z80_ram: Vec<u8>,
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
    }

    pub fn read_u8(&self, addr: u32) -> u8 {
        let addr24 = addr & 0x00FF_FFFF;
        match addr24 {
            0x00_0000..=0x3F_FFFF => self.rom.get(addr24 as usize).copied().unwrap_or(0xFF),
            0xA0_0000..=0xA0_1FFF => self.z80_ram[(addr24 & 0x1FFF) as usize],
            0xE0_0000..=0xFF_FFFF => self.work_ram[(addr24 & 0xFFFF) as usize],
            _ => 0xFF,
        }
    }

    pub fn write_u8(&mut self, addr: u32, value: u8) {
        let addr24 = addr & 0x00FF_FFFF;
        match addr24 {
            0xA0_0000..=0xA0_1FFF => self.z80_ram[(addr24 & 0x1FFF) as usize] = value,
            0xE0_0000..=0xFF_FFFF => self.work_ram[(addr24 & 0xFFFF) as usize] = value,
            _ => {}
        }
    }

    pub fn read_u16_be(&self, addr: u32) -> u16 {
        let hi = self.read_u8(addr);
        let lo = self.read_u8(addr.wrapping_add(1));
        u16::from_be_bytes([hi, lo])
    }

    pub fn write_u16_be(&mut self, addr: u32, value: u16) {
        let [hi, lo] = value.to_be_bytes();
        self.write_u8(addr, hi);
        self.write_u8(addr.wrapping_add(1), lo);
    }

    pub fn read_u32_be(&self, addr: u32) -> u32 {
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
