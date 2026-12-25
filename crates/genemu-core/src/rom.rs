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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SramMode {
    Word16 = 0,
    EvenOnly = 1,
    OddOnly = 2,
}

impl SramMode {
    pub fn from_header_byte(b: u8) -> Self {
        match (b >> 3) & 0x03 {
            0x03 => SramMode::OddOnly,
            0x02 => SramMode::EvenOnly,
            _ => SramMode::Word16,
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
    pub sram_mode: SramMode,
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
        let sram_mode = if sram_enabled {
            SramMode::from_header_byte(rom[0x1B2])
        } else {
            SramMode::OddOnly
        };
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
            sram_mode,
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

/// Builds a clean-room 4 KB Sega Genesis homebrew showcase ROM with real M68000 code
/// that configures all YM7101 VDP registers, DMA-loads CRAM/VRAM palettes and tiles,
/// draws Plane B, Plane A, Window, and Sprites, and animates scroll + sprites via V-Int.
pub fn build_cleanroom_homebrew_rom() -> Vec<u8> {
    let mut rom = vec![0u8; 4096];

    // M68k vector table: SSP = 0x00FFFE00, Reset PC = 0x00000200, Level 6 V-Int = 0x00000300
    rom[0x000..0x004].copy_from_slice(&0x00FF_FE00u32.to_be_bytes());
    rom[0x004..0x008].copy_from_slice(&0x0000_0200u32.to_be_bytes());
    rom[0x078..0x07C].copy_from_slice(&0x0000_0300u32.to_be_bytes());

    // Genesis Cartridge Header (0x100..0x200)
    rom[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
    rom[0x120..0x150].copy_from_slice(b"SOVEREIGN CLEAN-ROOM VDP TEST                   ");
    rom[0x150..0x180].copy_from_slice(b"SOVEREIGN CLEAN-ROOM VDP TEST                   ");
    rom[0x180..0x18E].copy_from_slice(b"GM 00000001-00");
    rom[0x1A0..0x1A4].copy_from_slice(&0x0000_0000u32.to_be_bytes());
    rom[0x1A4..0x1A8].copy_from_slice(&0x0000_0FFFu32.to_be_bytes());
    rom[0x1F0..0x1F3].copy_from_slice(b"JUE");

    // --- CRAM palette table at ROM 0x0400 (16 words = 32 bytes) ---
    let palette: [u16; 16] = [
        0x0000, // 0: Transparent
        0x0620, // 1: Deep Navy Backdrop
        0x0CE0, // 2: Cyan
        0x00CE, // 3: Gold
        0x026E, // 4: Coral
        0x0EEE, // 5: White
        0x04C4, // 6: Emerald
        0x0E6A, // 7: Magenta
        0x0222, 0x0444, 0x0666, 0x0888, 0x0AAA, 0x0CCC, 0x008E, 0x0E80,
    ];
    for (i, &c) in palette.iter().enumerate() {
        let off = 0x0400 + i * 2;
        rom[off..off + 2].copy_from_slice(&c.to_be_bytes());
    }

    // --- 4x 8x8 4bpp Tile Patterns at ROM 0x0440 (128 bytes = 64 words) ---
    // Tile 1 (Plane B checkerboard colors 2/6)
    for y in 0..8usize {
        for x_pair in 0..4usize {
            let p0 = if ((x_pair * 2) ^ y) & 2 == 0 {
                2u8
            } else {
                6u8
            };
            let p1 = if ((x_pair * 2 + 1) ^ y) & 2 == 0 {
                2u8
            } else {
                6u8
            };
            rom[0x0440 + y * 4 + x_pair] = (p0 << 4) | p1;
        }
    }
    // Tile 2 (Plane A diagonal stripe color 3 on transparent)
    for y in 0..8usize {
        for x_pair in 0..4usize {
            let p0 = if (x_pair * 2 + y) % 4 == 0 { 3u8 } else { 0u8 };
            let p1 = if (x_pair * 2 + 1 + y) % 4 == 0 {
                3u8
            } else {
                0u8
            };
            rom[0x0460 + y * 4 + x_pair] = (p0 << 4) | p1;
        }
    }
    // Tile 3 (Window header bar color 5 border + color 7 fill)
    for y in 0..8usize {
        let byte = if y == 0 || y == 7 { 0x55 } else { 0x77 };
        for x_pair in 0..4usize {
            rom[0x0480 + y * 4 + x_pair] = byte;
        }
    }
    // Tile 4 (Sprite diamond color 4 + center 5)
    for y in 0..8usize {
        for x_pair in 0..4usize {
            let px = |x: usize| -> u8 {
                let d = x.abs_diff(3) + y.abs_diff(3);
                if d <= 1 {
                    5
                } else if d <= 3 {
                    4
                } else {
                    0
                }
            };
            rom[0x04A0 + y * 4 + x_pair] = (px(x_pair * 2) << 4) | px(x_pair * 2 + 1);
        }
    }

    // --- Helper to emit M68000 machine words at an offset ---
    let mut emit = |off: &mut usize, words: &[u16]| {
        for &w in words {
            rom[*off..*off + 2].copy_from_slice(&w.to_be_bytes());
            *off += 2;
        }
    };

    // --- Main Program at 0x0200 ---
    let mut pc = 0x0200usize;
    // LEA ($00C00004).L, A0 (VDP Control) ; LEA ($00C00000).L, A1 (VDP Data)
    emit(&mut pc, &[0x41F9, 0x00C0, 0x0004]);
    emit(&mut pc, &[0x43F9, 0x00C0, 0x0000]);

    // Configure VDP registers: Display ON, V-Int ON, DMA ON, H40, Planes A=$C000 Win=$A000 B=$E000 SAT=$F800 HScroll=$FC00
    let vdp_init: &[u16] = &[
        0x8004, 0x8174, 0x8230, 0x8328, 0x8407, 0x857C, 0x8701, 0x8B00, 0x8C81, 0x8D3F, 0x8F02,
        0x9001, 0x9100, 0x9202,
    ];
    for &regw in vdp_init {
        emit(&mut pc, &[0x30BC, regw]); // MOVE.W #regw, (A0)
    }

    // 1) 68k -> CRAM DMA: 16 words from ROM 0x0400 (word addr 0x0200) -> CRAM 0x0000 (cmd 0xC000_0080)
    emit(
        &mut pc,
        &[
            0x30BC, 0x9310, // len lo = 16
            0x30BC, 0x9400, // len hi = 0
            0x30BC, 0x9500, // src lo = 0x00
            0x30BC, 0x9602, // src mid = 0x02 (0x0400 >> 1)
            0x30BC, 0x9700, // src hi = 0x00 (68k DMA)
            0x20BC, 0xC000, 0x0080, // MOVE.L #$C0000080, (A0) -> trigger CRAM DMA
        ],
    );

    // 2) 68k -> VRAM DMA: 64 words from ROM 0x0440 (word addr 0x0220) -> VRAM 0x0020 (tiles 1..4)
    emit(
        &mut pc,
        &[
            0x30BC, 0x9340, // len = 64 words
            0x30BC, 0x9400, 0x30BC, 0x9520, // src lo = 0x20
            0x30BC, 0x9602, // src mid = 0x02
            0x30BC, 0x9700, 0x20BC, 0x4020, 0x0080, // VRAM write + DMA at 0x0020
        ],
    );

    // 3) Fill Plane B ($E000, 2048 words) with Tile 1 (0x0001)
    emit(
        &mut pc,
        &[
            0x20BC, 0x6000, 0x0003, // VRAM write at $E000
            0x303C, 0x07FF, // MOVE.W #2047, D0
            0x32BC, 0x0001, // loop: MOVE.W #$0001, (A1)
            0x51C8, 0xFFFA, // DBRA D0, -6
        ],
    );

    // 4) Fill Plane A ($C000, 2048 words) with Tile 2 (0x0002)
    emit(
        &mut pc,
        &[
            0x20BC, 0x4000, 0x0003, // VRAM write at $C000
            0x303C, 0x07FF, // MOVE.W #2047, D0
            0x32BC, 0x0002, // MOVE.W #$0002, (A1)
            0x51C8, 0xFFFA, // DBRA D0, -6
        ],
    );

    // 5) Fill Window ($A000, 128 words = top 2 rows) with high-pri Tile 3 (0x8003)
    emit(
        &mut pc,
        &[
            0x20BC, 0x6000, 0x0002, // VRAM write at $A000
            0x303C, 0x007F, // MOVE.W #127, D0
            0x32BC, 0x8003, // MOVE.W #$8003, (A1)
            0x51C8, 0xFFFA, // DBRA D0, -6
        ],
    );

    // 6) Write 2 Sprites into SAT ($F800)
    emit(
        &mut pc,
        &[
            0x20BC, 0x7800, 0x0003, // VRAM write at $F800
            0x32BC, 0x00C0, // Spr 0 Y = 192 (screen y = 64)
            0x32BC, 0x0001, // 1x1 tile, link = 1
            0x32BC, 0x8004, // hi-pri tile 4
            0x32BC, 0x00A0, // X = 160 (screen x = 32)
            0x32BC, 0x0100, // Spr 1 Y = 256 (screen y = 128)
            0x32BC, 0x0000, // 1x1 tile, link = 0
            0x32BC, 0x8004, // hi-pri tile 4
            0x32BC, 0x0100, // X = 256 (screen x = 128)
        ],
    );

    // Clear Work RAM frame counter at $FF0000 and enter V-Int wait loop
    emit(
        &mut pc,
        &[
            0x4279, 0x00FF, 0x0000, // CLR.W ($00FF0000).L
            0x4E72, 0x2000, // loop: STOP #$2000 (enable IRQs and wait for V-Int)
            0x60FA, // BRA.S -6 (back to STOP)
        ],
    );
    assert!(pc <= 0x0300, "Main init exceeded 0x0300");

    // --- V-Int Handler at 0x0300 ---
    let mut vpc = 0x0300usize;
    emit(
        &mut vpc,
        &[
            0x5279, 0x00FF, 0x0000, // ADDQ.W #1, ($00FF0000).L
            0x3039, 0x00FF, 0x0000, // MOVE.W ($00FF0000).L, D0
            0x3200, // MOVE.W D0, D1
            0x4441, // NEG.W D1
            // Write H-Scroll table at VRAM $FC00: Plane A = D0, Plane B = -D0
            0x23FC, 0x7C00, 0x0003, 0x00C0, 0x0004, // MOVE.L #$7C000003, ($00C00004).L
            0x33C0, 0x00C0, 0x0000, // MOVE.W D0, ($00C00000).L
            0x33C1, 0x00C0, 0x0000, // MOVE.W D1, ($00C00000).L
            // Animate Sprite 0 X at VRAM $F806: X = 128 + (D0 & 0xFF)
            0x0240, 0x00FF, // ANDI.W #$00FF, D0
            0x0640, 0x0080, // ADDI.W #$0080, D0
            0x23FC, 0x7806, 0x0003, 0x00C0, 0x0004, // MOVE.L #$78060003, ($00C00004).L
            0x33C0, 0x00C0, 0x0000, // MOVE.W D0, ($00C00000).L
            0x4E73, // RTE
        ],
    );
    assert!(vpc <= 0x0400, "V-Int handler exceeded 0x0400");

    let csum = compute_genesis_checksum(&rom);
    rom[0x18E..0x190].copy_from_slice(&csum.to_be_bytes());
    rom
}
