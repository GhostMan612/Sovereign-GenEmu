//! YM7101 VDP three hardware DMA modes: 68k->VDP (128 KB wrap), VRAM Fill, and VRAM Copy.

use super::Vdp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DmaTrigger {
    None,
    From68k,
}

impl Vdp {
    /// Mode 1: 68000 -> VDP (VRAM / CRAM / VSRAM) DMA with exact 128 KB (`0x1FFFF`) source wrap.
    pub fn execute_dma_68k<F>(&mut self, mut read_bus_u16: F)
    where
        F: FnMut(u32) -> u16,
    {
        let len = self.dma_length();
        let src_high = u32::from(self.regs[0x17] & 0x7F) << 17;
        let mut src_low = (((u32::from(self.regs[0x16])) << 8) | u32::from(self.regs[0x15])) << 1;

        for _ in 0..len {
            let word = read_bus_u16(src_high | (src_low & 0x1_FFFF));
            self.write_target_word(word);
            src_low = (src_low.wrapping_add(2)) & 0x1_FFFF;
        }

        // Update source and zero length registers as on hardware.
        let src_words = src_low >> 1;
        self.regs[0x15] = (src_words & 0xFF) as u8;
        self.regs[0x16] = ((src_words >> 8) & 0xFF) as u8;
        self.regs[0x13] = 0;
        self.regs[0x14] = 0;

        // Approximate 68k DMA bus stall (converted to 68k cycles in scheduler).
        self.dma_stall_m68k_cycles = self.dma_stall_m68k_cycles.saturating_add(len * 4);
    }

    /// Mode 2: VRAM Fill triggered by the Data Port write following a DMA-fill control command.
    /// Writes low byte to `VRAM[addr]`, then repeats `len` times: `addr += inc`, `VRAM[addr ^ 1] = high`.
    pub(crate) fn execute_dma_fill(&mut self, val: u16) {
        let low = (val & 0xFF) as u8;
        let high = (val >> 8) as u8;
        self.vram[usize::from(self.addr)] = low;

        let len = self.dma_length();
        let inc = u16::from(self.auto_increment());
        for _ in 0..len {
            self.addr = self.addr.wrapping_add(inc);
            self.vram[usize::from(self.addr) ^ 1] = high;
        }

        self.regs[0x13] = 0;
        self.regs[0x14] = 0;
        self.dma_fill_pending = false;
    }

    /// Mode 3: VRAM-to-VRAM Copy.
    pub(crate) fn execute_dma_copy(&mut self) {
        let len = self.dma_length();
        let mut src = (u16::from(self.regs[0x16]) << 8) | u16::from(self.regs[0x15]);
        let inc = u16::from(self.auto_increment());

        for _ in 0..len {
            let byte = self.vram[usize::from(src) ^ 1];
            self.vram[usize::from(self.addr) ^ 1] = byte;
            src = src.wrapping_add(1);
            self.addr = self.addr.wrapping_add(inc);
        }

        self.regs[0x15] = (src & 0xFF) as u8;
        self.regs[0x16] = (src >> 8) as u8;
        self.regs[0x13] = 0;
        self.regs[0x14] = 0;
    }
}
