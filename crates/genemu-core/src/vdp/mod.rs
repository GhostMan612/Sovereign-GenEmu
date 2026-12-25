//! YM7101 VDP state, control/data ports, HV counter, and interrupt latching (WO-004 Part 1).

pub mod dma;
pub mod registers;

use dma::DmaTrigger;
use registers::{
    STATUS_FIFO_EMPTY, STATUS_HB, STATUS_ODD, STATUS_PAL, STATUS_SCOL, STATUS_SOVR, STATUS_VB,
    STATUS_VINT,
};

pub const VRAM_BYTES: usize = 64 * 1024;
pub const CRAM_WORDS: usize = 64;
pub const VSRAM_WORDS: usize = 40;
pub const VDP_REG_COUNT: usize = 24;

#[derive(Debug, Clone)]
pub struct Vdp {
    pub vram: Vec<u8>,
    pub cram: [u16; CRAM_WORDS],
    pub vsram: [u16; VSRAM_WORDS],
    pub regs: [u8; VDP_REG_COUNT],

    pub control_pending: bool,
    pub code: u8,
    pub addr: u16,
    pub dma_fill_pending: bool,
    pub dma_stall_m68k_cycles: u32,

    pub pal_mode: bool,
    pub in_vblank: bool,
    pub in_hblank: bool,
    pub odd_frame: bool,
    pub status_vint: bool,
    pub status_soverflow: bool,
    pub status_scollision: bool,

    pub vint_irq_pending: bool,
    pub hint_irq_pending: bool,
    pub hint_counter: u8,

    pub current_line: u16,
    pub current_h_counter: u8,
}

impl Default for Vdp {
    fn default() -> Self {
        Self::new()
    }
}

impl Vdp {
    pub fn new() -> Self {
        Self {
            vram: vec![0u8; VRAM_BYTES],
            cram: [0u16; CRAM_WORDS],
            vsram: [0u16; VSRAM_WORDS],
            regs: [0u8; VDP_REG_COUNT],
            control_pending: false,
            code: 0,
            addr: 0,
            dma_fill_pending: false,
            dma_stall_m68k_cycles: 0,
            pal_mode: false,
            in_vblank: false,
            in_hblank: false,
            odd_frame: false,
            status_vint: false,
            status_soverflow: false,
            status_scollision: false,
            vint_irq_pending: false,
            hint_irq_pending: false,
            hint_counter: 0,
            current_line: 0,
            current_h_counter: 0,
        }
    }

    pub fn reset(&mut self, pal_mode: bool) {
        self.vram.fill(0);
        self.cram.fill(0);
        self.vsram.fill(0);
        self.regs.fill(0);
        self.control_pending = false;
        self.code = 0;
        self.addr = 0;
        self.dma_fill_pending = false;
        self.dma_stall_m68k_cycles = 0;
        self.pal_mode = pal_mode;
        self.in_vblank = false;
        self.in_hblank = false;
        self.odd_frame = false;
        self.status_vint = false;
        self.status_soverflow = false;
        self.status_scollision = false;
        self.vint_irq_pending = false;
        self.hint_irq_pending = false;
        self.hint_counter = 0;
        self.current_line = 0;
        self.current_h_counter = 0;
    }

    /// Writes a 16-bit word to the VDP Control Port (`0xC00004` / `0xC00006`).
    pub fn write_control(&mut self, word: u16) -> DmaTrigger {
        if !self.control_pending {
            if (word & 0xC000) == 0x8000 {
                // Direct register write `100R_RRRR_DDDD_DDDD`
                let reg = ((word >> 8) & 0x1F) as usize;
                if reg < VDP_REG_COUNT {
                    self.regs[reg] = (word & 0xFF) as u8;
                }
                // Hardware also updates low addr/code bits and clears pending latch.
                self.addr = (self.addr & 0xC000) | (word & 0x3FFF);
                self.code = (self.code & 0x3C) | (((word >> 14) & 0x03) as u8);
                return DmaTrigger::None;
            }
            // First half of 32-bit command word
            self.addr = (self.addr & 0xC000) | (word & 0x3FFF);
            self.code = (self.code & 0x3C) | (((word >> 14) & 0x03) as u8);
            self.control_pending = true;
            return DmaTrigger::None;
        }

        // Second half of 32-bit command word
        self.addr = (self.addr & 0x3FFF) | ((word & 0x0003) << 14);
        self.code = (self.code & 0x03) | (((word >> 2) & 0x3C) as u8);
        self.control_pending = false;

        if (self.code & 0x20) != 0 && self.dma_enabled() {
            match self.regs[0x17] & 0xC0 {
                0x80 => {
                    self.dma_fill_pending = true;
                    DmaTrigger::None
                }
                0xC0 => {
                    self.execute_dma_copy();
                    DmaTrigger::None
                }
                _ => DmaTrigger::From68k,
            }
        } else {
            DmaTrigger::None
        }
    }

    /// Reads the 16-bit VDP Status Register (`0xC00004`), always clearing `control_pending`
    /// and resetting `VINT`, `SOVR`, and `SCOL` flags.
    pub fn read_status(&mut self) -> u16 {
        self.control_pending = false;
        let mut status = STATUS_FIFO_EMPTY;
        if self.pal_mode {
            status |= STATUS_PAL;
        }
        if self.in_hblank {
            status |= STATUS_HB;
        }
        if self.in_vblank || !self.display_enabled() {
            status |= STATUS_VB;
        }
        if self.odd_frame {
            status |= STATUS_ODD;
        }
        if self.status_scollision {
            status |= STATUS_SCOL;
        }
        if self.status_soverflow {
            status |= STATUS_SOVR;
        }
        if self.status_vint {
            status |= STATUS_VINT;
        }
        self.status_vint = false;
        self.status_soverflow = false;
        self.status_scollision = false;
        status
    }

    /// Reads the 16-bit HV Counter (`0xC00008..0xC0000E`).
    pub fn read_hv_counter(&self) -> u16 {
        let v = if self.pal_mode {
            if self.current_line <= 0x102 {
                self.current_line as u8
            } else {
                (self.current_line.wrapping_sub(0x39)) as u8
            }
        } else if self.current_line <= 0xEA {
            self.current_line as u8
        } else {
            (self.current_line.wrapping_sub(6)) as u8
        };
        (u16::from(v) << 8) | u16::from(self.current_h_counter)
    }

    /// Writes a 16-bit word to the VDP Data Port (`0xC00000` / `0xC00002`).
    pub fn write_data(&mut self, val: u16) {
        self.control_pending = false;
        if self.dma_fill_pending {
            self.execute_dma_fill(val);
            return;
        }
        self.write_target_word(val);
    }

    pub(crate) fn write_target_word(&mut self, val: u16) {
        match self.code & 0x0F {
            0x01 => {
                // VRAM Write (odd addresses byte-swap on Genesis VDP)
                let a = usize::from(self.addr);
                if (a & 1) == 0 {
                    self.vram[a] = (val >> 8) as u8;
                    self.vram[a | 1] = val as u8;
                } else {
                    self.vram[a & !1] = val as u8;
                    self.vram[a] = (val >> 8) as u8;
                }
            }
            0x03 => {
                // CRAM Write (64 x 9-bit `0000_BBB0_GGG0_RRR0`)
                let idx = usize::from((self.addr >> 1) & 0x3F);
                self.cram[idx] = val & 0x0EEE;
            }
            0x05 => {
                // VSRAM Write (40 x 10-bit)
                let idx = usize::from((self.addr >> 1) & 0x3F);
                if idx < VSRAM_WORDS {
                    self.vsram[idx] = val & 0x03FF;
                }
            }
            _ => {}
        }
        self.addr = self.addr.wrapping_add(u16::from(self.auto_increment()));
    }

    /// Reads a 16-bit word from the VDP Data Port (`0xC00000` / `0xC00002`).
    pub fn read_data(&mut self) -> u16 {
        self.control_pending = false;
        let word = match self.code & 0x0F {
            0x00 => {
                let a = usize::from(self.addr) & !1;
                u16::from_be_bytes([self.vram[a], self.vram[a | 1]])
            }
            0x08 => {
                let idx = usize::from((self.addr >> 1) & 0x3F);
                self.cram[idx]
            }
            0x04 => {
                let idx = usize::from((self.addr >> 1) & 0x3F);
                if idx < VSRAM_WORDS {
                    self.vsram[idx]
                } else {
                    0
                }
            }
            _ => 0,
        };
        self.addr = self.addr.wrapping_add(u16::from(self.auto_increment()));
        word
    }

    /// Triggered at `line == active_height`: sets V-Blank & VINT flags and latches V-Int IRQ.
    pub fn trigger_vblank(&mut self) {
        self.in_vblank = true;
        self.status_vint = true;
        self.vint_irq_pending = true;
    }

    /// Decrements the H-Int line counter; reloads from `reg[$0A]` and latches H-Int on underflow.
    pub fn tick_hint_counter(&mut self) {
        if self.hint_counter == 0 {
            self.hint_counter = self.hint_reload();
            self.hint_irq_pending = true;
        } else {
            self.hint_counter -= 1;
        }
    }

    pub fn reload_hint_counter(&mut self) {
        self.hint_counter = self.hint_reload();
    }

    /// Highest currently pending and enabled 68k interrupt level (6 = V-Int, 4 = H-Int, 0 = none).
    pub fn pending_68k_irq(&self) -> u8 {
        if self.vint_irq_pending && self.vint_enabled() {
            6
        } else if self.hint_irq_pending && self.hint_enabled() {
            4
        } else {
            0
        }
    }

    /// Called when the 68k acknowledges an interrupt level.
    pub fn ack_irq(&mut self, level: u8) {
        match level {
            6 => {
                self.vint_irq_pending = false;
                self.status_vint = false;
            }
            4 => {
                self.hint_irq_pending = false;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::MemoryBus;
    use registers::{cram_to_rgba, Brightness, CRAM_HIGHLIGHT, CRAM_NORMAL, CRAM_SHADOW};

    fn make_vdp_cmd(code: u8, addr: u16) -> (u16, u16) {
        let hi = (u16::from(code & 0x03) << 14) | (addr & 0x3FFF);
        let lo = (u16::from(code & 0x3C) << 2) | ((addr >> 14) & 0x0003);
        (hi, lo)
    }

    #[test]
    fn cram_luts_match_measured_hardware_curves() {
        // Max white 0x0EEE -> index 7 in R, G, B
        assert_eq!(
            cram_to_rgba(0x0EEE, Brightness::Normal),
            [255, 255, 255, 255]
        );
        assert_eq!(
            cram_to_rgba(0x0EEE, Brightness::Shadow),
            [130, 130, 130, 255]
        );
        assert_eq!(
            cram_to_rgba(0x0000, Brightness::Highlight),
            [130, 130, 130, 255]
        );
        // R=3, G=5, B=2 -> 0b0000_0100_1010_0110 = 0x04A6
        assert_eq!(
            cram_to_rgba(0x04A6, Brightness::Normal),
            [CRAM_NORMAL[3], CRAM_NORMAL[5], CRAM_NORMAL[2], 255]
        );
        assert_eq!(
            cram_to_rgba(0x04A6, Brightness::Shadow),
            [CRAM_SHADOW[3], CRAM_SHADOW[5], CRAM_SHADOW[2], 255]
        );
        assert_eq!(
            cram_to_rgba(0x04A6, Brightness::Highlight),
            [CRAM_HIGHLIGHT[3], CRAM_HIGHLIGHT[5], CRAM_HIGHLIGHT[2], 255]
        );
    }

    #[test]
    fn control_latch_reset_on_status_or_data_and_port_mirroring() {
        let mut bus = MemoryBus::new();
        // Write register 15 (auto-increment = 2) via mirrored VDP address 0xC00006 & 0xD80004
        bus.write_u16_be(0xC0_0006, 0x8F02);
        assert_eq!(bus.vdp.auto_increment(), 2);

        // Start 32-bit control latch via mirror 0xD80004 (0xD80004 & 0xE700E0 == 0xC00000)
        bus.write_u16_be(0xD8_0004, 0x4000);
        assert!(bus.vdp.control_pending);

        // Reading status ALWAYS clears control_pending
        let status = bus.read_u16_be(0xC0_0004);
        assert_ne!(status & STATUS_FIFO_EMPTY, 0);
        assert!(!bus.vdp.control_pending);

        // Start latch again and confirm Data Port access also clears control_pending
        bus.write_u16_be(0xC0_0004, 0x4000);
        assert!(bus.vdp.control_pending);
        bus.write_u16_be(0xC0_0000, 0x1234);
        assert!(!bus.vdp.control_pending);
    }

    #[test]
    fn dma_68k_to_vram_and_cram_with_128kb_source_wrap() {
        let mut rom = vec![0u8; 256 * 1024];
        // Place sentinel words right before and after 128 KB boundary (0x01FFFE wraps to 0x000000!)
        rom[0x01_FFFE..0x02_0000].copy_from_slice(&0xAA11u16.to_be_bytes());
        rom[0x00_0000..0x00_0002].copy_from_slice(&0xBB22u16.to_be_bytes());
        rom[0x02_0000..0x02_0002].copy_from_slice(&0xDEADu16.to_be_bytes()); // Must NOT be read!

        let mut bus = MemoryBus::new();
        bus.load_rom(&rom);

        // Enable DMA (reg 1 = 0x10), auto-inc = 2 (reg 15 = 2)
        bus.write_u16_be(0xC0_0004, 0x8110);
        bus.write_u16_be(0xC0_0004, 0x8F02);
        // Length = 2 words (reg 19 = 2, reg 20 = 0)
        bus.write_u16_be(0xC0_0004, 0x9302);
        bus.write_u16_be(0xC0_0004, 0x9400);
        // Source = 0x01FFFE -> word addr = 0x00FFFF (reg 21 = 0xFF, reg 22 = 0xFF, reg 23 = 0x00)
        bus.write_u16_be(0xC0_0004, 0x95FF);
        bus.write_u16_be(0xC0_0004, 0x96FF);
        bus.write_u16_be(0xC0_0004, 0x9700);

        // Trigger 68k -> VRAM DMA at VRAM 0x0100 (code 0x21 = CD5 | VRAM Write)
        let (hi, lo) = make_vdp_cmd(0x21, 0x0100);
        bus.write_u16_be(0xC0_0004, hi);
        bus.write_u16_be(0xC0_0004, lo);

        assert_eq!(
            u16::from_be_bytes([bus.vdp.vram[0x0100], bus.vdp.vram[0x0101]]),
            0xAA11
        );
        // Wrapped to 0x000000 (0xBB22), NOT 0x020000 (0xDEAD)!
        assert_eq!(
            u16::from_be_bytes([bus.vdp.vram[0x0102], bus.vdp.vram[0x0103]]),
            0xBB22
        );
    }

    #[test]
    fn dma_vram_fill_and_vram_copy_and_zero_length_65536() {
        let mut bus = MemoryBus::new();
        bus.write_u16_be(0xC0_0004, 0x8110); // DMA enable
        bus.write_u16_be(0xC0_0004, 0x8F02); // auto-inc = 2
        bus.write_u16_be(0xC0_0004, 0x9303); // len = 3
        bus.write_u16_be(0xC0_0004, 0x9400);
        bus.write_u16_be(0xC0_0004, 0x9780); // VRAM Fill mode

        let (hi, lo) = make_vdp_cmd(0x21, 0x0200);
        bus.write_u16_be(0xC0_0004, hi);
        bus.write_u16_be(0xC0_0004, lo);
        assert!(bus.vdp.dma_fill_pending);

        // Data write triggers fill: low byte 0x34 -> VRAM[0x200], then 3x high byte 0x78 -> (addr+=2)^1
        bus.write_u16_be(0xC0_0000, 0x7834);
        assert!(!bus.vdp.dma_fill_pending);
        assert_eq!(bus.vdp.vram[0x0200], 0x34);
        assert_eq!(bus.vdp.vram[0x0203], 0x78);
        assert_eq!(bus.vdp.vram[0x0205], 0x78);
        assert_eq!(bus.vdp.vram[0x0207], 0x78);

        // Test VRAM Copy from 0x0200 -> 0x0400 (len=4, inc=1)
        bus.vdp.vram[0x0200] = 0x10;
        bus.vdp.vram[0x0201] = 0x20;
        bus.vdp.vram[0x0202] = 0x30;
        bus.vdp.vram[0x0203] = 0x40;
        bus.write_u16_be(0xC0_0004, 0x8F01);
        bus.write_u16_be(0xC0_0004, 0x9304);
        bus.write_u16_be(0xC0_0004, 0x9400);
        bus.write_u16_be(0xC0_0004, 0x9500);
        bus.write_u16_be(0xC0_0004, 0x9602);
        bus.write_u16_be(0xC0_0004, 0x97C0); // VRAM Copy mode
        let (hi2, lo2) = make_vdp_cmd(0x30, 0x0400); // CD5|CD4 = 0x30
        bus.write_u16_be(0xC0_0004, hi2);
        bus.write_u16_be(0xC0_0004, lo2);
        assert_eq!(&bus.vdp.vram[0x0400..0x0404], &[0x10, 0x20, 0x30, 0x40]);

        // Verify DMA length 0x0000 executes 65,536 transfers
        bus.write_u16_be(0xC0_0004, 0x9300);
        bus.write_u16_be(0xC0_0004, 0x9400);
        assert_eq!(bus.vdp.dma_length(), 65_536);
        bus.write_u16_be(0xC0_0004, 0x9780);
        let (hi3, lo3) = make_vdp_cmd(0x21, 0x0000);
        bus.write_u16_be(0xC0_0004, hi3);
        bus.write_u16_be(0xC0_0004, lo3);
        bus.write_u16_be(0xC0_0000, 0x5A5A);
        assert!(bus.vdp.vram.iter().all(|&b| b == 0x5A));
    }

    #[test]
    fn hint_and_vint_latching_and_clearing() {
        let mut vdp = Vdp::new();
        vdp.write_control(0x8010); // IE1 (H-Int enable)
        vdp.write_control(0x8120); // IE0 (V-Int enable)
        vdp.write_control(0x8A01); // H-Int reload = 1
        vdp.reload_hint_counter();
        assert_eq!(vdp.pending_68k_irq(), 0);

        vdp.tick_hint_counter(); // 1 -> 0
        assert_eq!(vdp.pending_68k_irq(), 0);
        vdp.tick_hint_counter(); // 0 -> reload 1, assert H-Int!
        assert_eq!(vdp.pending_68k_irq(), 4);

        // V-Int has higher priority than H-Int (level 6 > level 4)
        vdp.trigger_vblank();
        assert_eq!(vdp.pending_68k_irq(), 6);
        assert_ne!(vdp.read_status() & STATUS_VINT, 0);
        assert_eq!(vdp.read_status() & STATUS_VINT, 0); // Cleared on status read

        vdp.ack_irq(6);
        assert_eq!(vdp.pending_68k_irq(), 4); // H-Int still pending
        vdp.ack_irq(4);
        assert_eq!(vdp.pending_68k_irq(), 0);
    }
}
