//! YM7101 VDP register accessors, status flags, and measured hardware color LUTs (`Blueprint 03`).

/// Measured YM7101 3-bit channel intensity tables (0..=7).
pub const CRAM_NORMAL: [u8; 8] = [0, 52, 87, 116, 144, 172, 206, 255];
pub const CRAM_SHADOW: [u8; 8] = [0, 29, 52, 70, 87, 101, 116, 130];
pub const CRAM_HIGHLIGHT: [u8; 8] = [130, 144, 158, 172, 187, 206, 228, 255];

/// VDP Status Register bits (`0xC00004` read).
pub const STATUS_PAL: u16 = 1 << 0;
pub const STATUS_DMA: u16 = 1 << 1;
pub const STATUS_HB: u16 = 1 << 2;
pub const STATUS_VB: u16 = 1 << 3;
pub const STATUS_ODD: u16 = 1 << 4;
pub const STATUS_SCOL: u16 = 1 << 5;
pub const STATUS_SOVR: u16 = 1 << 6;
pub const STATUS_VINT: u16 = 1 << 7;
pub const STATUS_FIFO_FULL: u16 = 1 << 8;
pub const STATUS_FIFO_EMPTY: u16 = 1 << 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brightness {
    Shadow,
    Normal,
    Highlight,
}

/// Decodes a 9-bit Genesis CRAM entry (`0000_BBB0_GGG0_RRR0`) to RGBA8888 using the measured LUT.
#[inline]
pub fn cram_to_rgba(entry: u16, brightness: Brightness) -> [u8; 4] {
    let lut = match brightness {
        Brightness::Shadow => &CRAM_SHADOW,
        Brightness::Normal => &CRAM_NORMAL,
        Brightness::Highlight => &CRAM_HIGHLIGHT,
    };
    let r = ((entry >> 1) & 7) as usize;
    let g = ((entry >> 5) & 7) as usize;
    let b = ((entry >> 9) & 7) as usize;
    [lut[r], lut[g], lut[b], 0xFF]
}

use super::Vdp;

impl Vdp {
    #[inline]
    pub fn hint_enabled(&self) -> bool {
        (self.regs[0x00] & 0x10) != 0
    }

    #[inline]
    pub fn display_enabled(&self) -> bool {
        (self.regs[0x01] & 0x40) != 0
    }

    #[inline]
    pub fn vint_enabled(&self) -> bool {
        (self.regs[0x01] & 0x20) != 0
    }

    #[inline]
    pub fn dma_enabled(&self) -> bool {
        (self.regs[0x01] & 0x10) != 0
    }

    #[inline]
    pub fn is_v30(&self) -> bool {
        self.pal_mode && (self.regs[0x01] & 0x08) != 0
    }

    #[inline]
    pub fn is_h40(&self) -> bool {
        (self.regs[0x0C] & 0x81) != 0
    }

    #[inline]
    pub fn shadow_highlight_enabled(&self) -> bool {
        (self.regs[0x0C] & 0x08) != 0
    }

    #[inline]
    pub fn active_width(&self) -> usize {
        if self.is_h40() {
            320
        } else {
            256
        }
    }

    #[inline]
    pub fn active_height(&self) -> usize {
        if self.is_v30() {
            240
        } else {
            224
        }
    }

    #[inline]
    pub fn plane_a_base(&self) -> usize {
        usize::from(self.regs[0x02] & 0x38) << 10
    }

    #[inline]
    pub fn window_base(&self) -> usize {
        let mask = if self.is_h40() { 0x3C } else { 0x3E };
        usize::from(self.regs[0x03] & mask) << 10
    }

    #[inline]
    pub fn plane_b_base(&self) -> usize {
        usize::from(self.regs[0x04] & 0x07) << 13
    }

    #[inline]
    pub fn sat_base(&self) -> usize {
        let mask = if self.is_h40() { 0x7E } else { 0x7F };
        usize::from(self.regs[0x05] & mask) << 9
    }

    #[inline]
    pub fn backdrop_index(&self) -> usize {
        usize::from(self.regs[0x07] & 0x3F)
    }

    #[inline]
    pub fn hint_reload(&self) -> u8 {
        self.regs[0x0A]
    }

    #[inline]
    pub fn hscroll_mode(&self) -> u8 {
        self.regs[0x0B] & 0x03
    }

    #[inline]
    pub fn vscroll_2cell_mode(&self) -> bool {
        (self.regs[0x0B] & 0x04) != 0
    }

    #[inline]
    pub fn hscroll_base(&self) -> usize {
        usize::from(self.regs[0x0D] & 0x3F) << 10
    }

    #[inline]
    pub fn auto_increment(&self) -> u8 {
        self.regs[0x0F]
    }

    /// Returns `(plane_width_tiles, plane_height_tiles)` from `reg[$10]`.
    #[inline]
    pub fn plane_dimensions(&self) -> (usize, usize) {
        let decode = |bits: u8| match bits & 3 {
            0 => 32,
            1 => 64,
            3 => 128,
            _ => 32,
        };
        (decode(self.regs[0x10]), decode(self.regs[0x10] >> 4))
    }

    #[inline]
    pub fn dma_length(&self) -> u32 {
        let raw = (u32::from(self.regs[0x14]) << 8) | u32::from(self.regs[0x13]);
        if raw == 0 {
            65_536
        } else {
            raw
        }
    }
}
