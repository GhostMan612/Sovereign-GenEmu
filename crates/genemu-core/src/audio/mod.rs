//! Sega Genesis Audio Subsystem: Zilog Z80, SN76489 PSG, YM2612 FM, and Stereo Resampler.

pub mod psg;
pub mod resampler;
pub mod ym2612;
pub mod z80;

use crate::bus::MemoryBus;
use z80::Z80Bus;

/// Adapter bridging the Z80 16-bit address space onto the Sega Genesis `MemoryBus`.
pub struct GenesisZ80Bus<'a> {
    pub bus: &'a mut MemoryBus,
}

impl Z80Bus for GenesisZ80Bus<'_> {
    fn read(&mut self, addr: u16) -> u8 {
        self.bus.z80_read(addr)
    }

    fn write(&mut self, addr: u16, val: u8) {
        self.bus.z80_write(addr, val);
    }

    fn in_port(&mut self, _port: u16) -> u8 {
        0xFF
    }

    fn out_port(&mut self, _port: u16, _val: u8) {}
}
