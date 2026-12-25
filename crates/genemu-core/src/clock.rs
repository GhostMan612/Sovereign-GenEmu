//! Deterministic integer Master Clock (MCLK) scanline scheduler (`ADR-0002`, `Blueprint 01`).

use crate::rom::Region;

pub const NTSC_MCLK_HZ: u64 = 53_693_175;
pub const PAL_MCLK_HZ: u64 = 53_203_424;

pub const MCLK_PER_SCANLINE: u32 = 3_420;
pub const MCLK_ACTIVE_WINDOW: u32 = 2_560;
pub const MCLK_HBLANK_WINDOW: u32 = 860;

pub const M68K_DIVIDER: u32 = 7;
pub const Z80_DIVIDER: u32 = 15;
pub const YM2612_DIVIDER: u32 = 1_008;
pub const PSG_DIVIDER: u32 = 240;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MasterClock {
    pub mclk_total: u64,
    pub m68k_rem: u32,
    pub z80_rem: u32,
    pub fm_rem: u32,
    pub psg_rem: u32,
}

impl MasterClock {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    #[inline]
    pub fn mclk_hz(region: Region) -> u64 {
        match region {
            Region::NtscU | Region::NtscJ => NTSC_MCLK_HZ,
            Region::Pal => PAL_MCLK_HZ,
        }
    }

    #[inline]
    pub fn step_mclk(&mut self, mclk: u32) -> ClockTicks {
        self.mclk_total = self.mclk_total.wrapping_add(u64::from(mclk));

        let m68k_sum = self.m68k_rem + mclk;
        let m68k = m68k_sum / M68K_DIVIDER;
        self.m68k_rem = m68k_sum % M68K_DIVIDER;

        let z80_sum = self.z80_rem + mclk;
        let z80 = z80_sum / Z80_DIVIDER;
        self.z80_rem = z80_sum % Z80_DIVIDER;

        let fm_sum = self.fm_rem + mclk;
        let fm = fm_sum / YM2612_DIVIDER;
        self.fm_rem = fm_sum % YM2612_DIVIDER;

        let psg_sum = self.psg_rem + mclk;
        let psg = psg_sum / PSG_DIVIDER;
        self.psg_rem = psg_sum % PSG_DIVIDER;

        ClockTicks { m68k, z80, fm, psg }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockTicks {
    pub m68k: u32,
    pub z80: u32,
    pub fm: u32,
    pub psg: u32,
}
