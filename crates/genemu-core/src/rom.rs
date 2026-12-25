//! Sega Genesis / Mega Drive cartridge header parser and IEEE CRC32 helper.

use crate::GenEmuError;

pub const MIN_ROM_BYTES: usize = 512;
pub const MAX_ROM_BYTES: usize = 10 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Region {
    NtscU = 0,
    NtscJ = 1,
    Pal = 2,
}

impl Region {
    pub fn from_byte(val: u8) -> Result<Self, GenEmuError> {
        match val {
            0 => Ok(Region::NtscU),
            1 => Ok(Region::NtscJ),
            2 => Ok(Region::Pal),
            _ => Err(GenEmuError::InvalidSaveState("unknown region code")),
        }
    }

    pub fn fps(self) -> f64 {
        match self {
            Region::NtscU | Region::NtscJ => 60.0,
            Region::Pal => 50.0,
        }
    }

    pub fn scanlines(self) -> u16 {
        match self {
            Region::NtscU | Region::NtscJ => 262,
            Region::Pal => 313,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RomHeader {
    pub console_name: String,
    pub domestic_title: String,
    pub overseas_title: String,
    pub serial_number: String,
    pub header_checksum: u16,
    pub computed_checksum: u16,
    pub rom_start: u32,
    pub rom_end: u32,
    pub sram_enabled: bool,
    pub sram_start: u32,
    pub sram_end: u32,
    pub region: Region,
    pub crc32: u32,
    pub size_bytes: usize,
}

impl RomHeader {
    pub fn parse(rom: &[u8]) -> Result<Self, GenEmuError> {
        if rom.len() < MIN_ROM_BYTES {
            return Err(GenEmuError::RomTooSmall(rom.len()));
        }
        if rom.len() > MAX_ROM_BYTES {
            return Err(GenEmuError::RomTooLarge(rom.len()));
        }
        // Detect interleaved Super Magic Drive (.smd) header signature.
        if rom.len() >= 512
            && rom[8] == 0xAA
            && rom[9] == 0xBB
            && (rom.len() - 512).is_multiple_of(16384)
        {
            return Err(GenEmuError::UnsupportedSmdFormat);
        }

        let console_name = read_ascii_trimmed(&rom[0x100..0x110]);
        let domestic_title = read_ascii_trimmed(&rom[0x120..0x150]);
        let overseas_title = read_ascii_trimmed(&rom[0x150..0x180]);
        let serial_number = read_ascii_trimmed(&rom[0x180..0x18E]);
        let header_checksum = u16::from_be_bytes([rom[0x18E], rom[0x18F]]);
        let computed_checksum = compute_genesis_checksum(rom);

        let rom_start = u32::from_be_bytes([rom[0x1A0], rom[0x1A1], rom[0x1A2], rom[0x1A3]]);
        let rom_end = u32::from_be_bytes([rom[0x1A4], rom[0x1A5], rom[0x1A6], rom[0x1A7]]);

        let sram_enabled = rom[0x1B0] == b'R' && rom[0x1B1] == b'A';
        let sram_start = if sram_enabled {
            u32::from_be_bytes([rom[0x1B4], rom[0x1B5], rom[0x1B6], rom[0x1B7]])
        } else {
            0
        };
        let sram_end = if sram_enabled {
            u32::from_be_bytes([rom[0x1B8], rom[0x1B9], rom[0x1BA], rom[0x1BB]])
        } else {
            0
        };

        let region_str = read_ascii_trimmed(&rom[0x1F0..0x200]);
        let region = detect_region(&region_str);
        let crc32 = crc32_ieee(rom);

        Ok(Self {
            console_name,
            domestic_title,
            overseas_title,
            serial_number,
            header_checksum,
            computed_checksum,
            rom_start,
            rom_end,
            sram_enabled,
            sram_start,
            sram_end,
            region,
            crc32,
            size_bytes: rom.len(),
        })
    }
}

fn read_ascii_trimmed(slice: &[u8]) -> String {
    slice
        .iter()
        .map(|&b| {
            if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                ' '
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn detect_region(region_field: &str) -> Region {
    if region_field.contains('U') {
        Region::NtscU
    } else if region_field.contains('J') {
        Region::NtscJ
    } else if region_field.contains('E') {
        Region::Pal
    } else {
        Region::NtscU
    }
}

/// Standard Sega Genesis ROM checksum: 16-bit big-endian sum from 0x0200 to EOF.
pub fn compute_genesis_checksum(rom: &[u8]) -> u16 {
    if rom.len() <= 0x200 {
        return 0;
    }
    let mut sum: u16 = 0;
    let mut i = 0x200;
    while i + 1 < rom.len() {
        let word = u16::from_be_bytes([rom[i], rom[i + 1]]);
        sum = sum.wrapping_add(word);
        i += 2;
    }
    sum
}

/// Standard IEEE 802.3 CRC32 (no external crate dependency).
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
