#![forbid(unsafe_code)]
//! Sovereign GenEmu — Zero-dependency clean-room Sega Genesis (Mega Drive) core.

pub mod audio;
pub mod bus;
pub mod clock;
pub mod cpu_m68k;
pub mod input;
pub mod rom;
pub mod savestate;
pub mod vdp;

use audio::resampler::AudioResampler;
use audio::z80::Z80;
use audio::GenesisZ80Bus;
use bus::{MemoryBus, WORK_RAM_BYTES, Z80_RAM_BYTES};
use clock::{MasterClock, MCLK_ACTIVE_WINDOW, MCLK_HBLANK_WINDOW, NTSC_MCLK_HZ};
use cpu_m68k::M68k;
use input::{ControllerPort, PadState, PadType};
use rom::{crc32_ieee, Region, RomHeader};
use savestate::{SaveStateHeader, SAVESTATE_VERSION};
use std::collections::VecDeque;
use std::fmt;
use vdp::{CRAM_WORDS, VDP_REG_COUNT, VRAM_BYTES, VSRAM_WORDS};

pub const MAX_FRAME_WIDTH: usize = 320;
pub const MAX_FRAME_HEIGHT: usize = 240;
pub const DEFAULT_ACTIVE_WIDTH: usize = 320;
pub const DEFAULT_ACTIVE_HEIGHT: usize = 224;
pub const DEFAULT_SAMPLE_RATE_HZ: u32 = 44_100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenEmuError {
    RomTooSmall(usize),
    RomTooLarge(usize),
    UnsupportedSmdFormat,
    NoRomLoaded,
    InvalidSaveState(&'static str),
}

impl fmt::Display for GenEmuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GenEmuError::RomTooSmall(n) => write!(f, "ROM too small ({n} bytes; minimum 512)"),
            GenEmuError::RomTooLarge(n) => write!(f, "ROM too large ({n} bytes; maximum 10 MB)"),
            GenEmuError::UnsupportedSmdFormat => {
                write!(
                    f,
                    "Interleaved .smd format is not supported; convert to raw .bin/.md"
                )
            }
            GenEmuError::NoRomLoaded => write!(f, "No ROM loaded"),
            GenEmuError::InvalidSaveState(msg) => write!(f, "Invalid save state: {msg}"),
        }
    }
}

impl std::error::Error for GenEmuError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameGeometry {
    pub width: usize,
    pub height: usize,
    pub frame_index: u64,
}

pub struct GenEmu {
    sample_rate: u32,
    header: Option<RomHeader>,
    clock: MasterClock,
    cpu: M68k,
    z80: Z80,
    bus: MemoryBus,
    pads: [PadState; 2],
    frame_index: u64,
    active_width: usize,
    active_height: usize,
    framebuffer: Vec<u8>,
    resampler: AudioResampler,
    audio_ring: VecDeque<i16>,
}

impl GenEmu {
    pub fn new(sample_rate: u32) -> Self {
        let rate = if sample_rate == 0 {
            DEFAULT_SAMPLE_RATE_HZ
        } else {
            sample_rate
        };
        Self {
            sample_rate: rate,
            header: None,
            clock: MasterClock::new(),
            cpu: M68k::new(),
            z80: Z80::new(),
            bus: MemoryBus::new(),
            pads: [PadState::default(); 2],
            frame_index: 0,
            active_width: DEFAULT_ACTIVE_WIDTH,
            active_height: DEFAULT_ACTIVE_HEIGHT,
            framebuffer: vec![0u8; MAX_FRAME_WIDTH * MAX_FRAME_HEIGHT * 4],
            resampler: AudioResampler::new(rate, NTSC_MCLK_HZ),
            audio_ring: VecDeque::with_capacity(8192),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn load_rom(&mut self, rom_bytes: &[u8]) -> Result<RomHeader, GenEmuError> {
        let parsed = RomHeader::parse(rom_bytes)?;
        self.bus.load_rom(rom_bytes);
        self.bus.region = parsed.region;
        self.header = Some(parsed.clone());
        self.reset(true);
        Ok(parsed)
    }

    pub fn header(&self) -> Option<&RomHeader> {
        self.header.as_ref()
    }

    pub fn reset(&mut self, hard: bool) {
        let region = self
            .header
            .as_ref()
            .map(|h| h.region)
            .unwrap_or(Region::NtscU);
        let is_pal = region == Region::Pal;
        self.frame_index = 0;
        self.active_width = DEFAULT_ACTIVE_WIDTH;
        self.active_height = DEFAULT_ACTIVE_HEIGHT;
        self.audio_ring.clear();
        self.resampler.reset(MasterClock::mclk_hz(region));
        self.framebuffer.fill(0);
        self.clock.reset();
        if hard {
            self.bus.clear_ram();
        }
        self.bus.vdp.reset(is_pal);
        self.bus.psg.reset();
        self.bus.ym2612.reset();
        self.bus.z80_bus_req = false;
        self.bus.z80_in_reset = true;
        self.bus.z80_reset_pending = false;
        self.bus.z80_bank = 0;
        self.z80.reset();
        self.z80.irq_line = false;
        self.cpu.genesis_tas_quirk = true;
        self.cpu.reset(&mut self.bus);
    }

    pub fn set_input(&mut self, port: usize, buttons: u16) {
        if let Some(pad) = self.pads.get_mut(port) {
            pad.set(buttons);
        }
        if let Some(io_port) = self.bus.ports.get_mut(port) {
            io_port.set_buttons(buttons);
        }
    }

    pub fn set_pad_type(&mut self, port: usize, pad_type: PadType) {
        if let Some(io_port) = self.bus.ports.get_mut(port) {
            io_port.pad_type = pad_type;
            io_port.reset();
        }
    }

    fn run_m68k_budget(&mut self, budget: u32) {
        let mut remaining = budget;
        while remaining > 0 {
            if self.bus.vdp.dma_stall_m68k_cycles > 0 {
                let consumed = remaining.min(self.bus.vdp.dma_stall_m68k_cycles);
                self.bus.vdp.dma_stall_m68k_cycles -= consumed;
                remaining -= consumed;
                continue;
            }
            let irq = self.bus.vdp.pending_68k_irq();
            self.cpu.pending_irq = irq;
            let prev_irq = irq;
            let spent = self.cpu.step(&mut self.bus);
            if prev_irq != 0 && self.cpu.pending_irq == 0 {
                self.bus.vdp.ack_irq(prev_irq);
            }
            if self.bus.z80_reset_pending {
                self.z80.reset();
                self.bus.z80_reset_pending = false;
            }
            remaining = remaining.saturating_sub(spent);
        }
    }

    fn run_audio_subsystems(&mut self, z80_budget: u32, psg_ticks: u32, fm_ticks: u32) {
        if self.bus.z80_reset_pending {
            self.z80.reset();
            self.bus.z80_reset_pending = false;
        }
        if self.bus.z80_can_run() {
            let mut rem = z80_budget;
            let mut zbus = GenesisZ80Bus { bus: &mut self.bus };
            while rem > 0 {
                let spent = self.z80.step(&mut zbus);
                rem = rem.saturating_sub(spent);
            }
        }
        for _ in 0..psg_ticks {
            self.bus.psg.tick();
        }
        let psg_out = self.bus.psg.output();
        for _ in 0..fm_ticks {
            let (fm_l, fm_r) = self.bus.ym2612.tick_sample();
            self.resampler
                .push_native_sample(fm_l, fm_r, psg_out, &mut self.audio_ring);
        }
    }

    /// Advances one full deterministic frame via the integer MCLK scanline scheduler (`ADR-0002`).
    pub fn step_frame(&mut self) -> FrameGeometry {
        let region = self
            .header
            .as_ref()
            .map(|h| h.region)
            .unwrap_or(Region::NtscU);
        let total_lines = usize::from(region.scanlines());
        let mut width = self.bus.vdp.active_width();
        let mut height = self.bus.vdp.active_height();

        self.bus.vdp.odd_frame = !self.bus.vdp.odd_frame;

        for line in 0..total_lines {
            self.bus.vdp.current_line = line as u16;
            if line == 0 {
                self.bus.vdp.in_vblank = false;
            }

            // 1. Active display window (2,560 MCLK)
            self.bus.vdp.in_hblank = false;
            self.bus.vdp.current_h_counter = 0x20;
            let active_ticks = self.clock.step_mclk(MCLK_ACTIVE_WINDOW);
            self.run_m68k_budget(active_ticks.m68k);
            self.run_audio_subsystems(active_ticks.z80, active_ticks.psg, active_ticks.fm);

            // Latch frame geometry after line 0's active window so power-on VDP init takes effect on Frame 0.
            if line == 0 {
                width = self.bus.vdp.active_width();
                height = self.bus.vdp.active_height();
                self.active_width = width;
                self.active_height = height;
            }

            // 2. Render active scanline & tick H-Int counter
            if line < height {
                self.bus
                    .vdp
                    .render_scanline(line, &mut self.framebuffer, width);
                self.bus.vdp.tick_hint_counter();
            } else {
                self.bus.vdp.reload_hint_counter();
            }

            // 3. V-Blank trigger at line == active_height (Z80 INT lasts 1 scanline / ~228 cycles)
            if line == height {
                self.bus.vdp.trigger_vblank();
                self.z80.irq_line = true;
            } else if line == height + 1 {
                self.z80.irq_line = false;
            }

            // 4. H-Blank window (860 MCLK)
            self.bus.vdp.in_hblank = true;
            self.bus.vdp.current_h_counter = 0xE8;
            let hblank_ticks = self.clock.step_mclk(MCLK_HBLANK_WINDOW);
            self.run_m68k_budget(hblank_ticks.m68k);
            self.run_audio_subsystems(hblank_ticks.z80, hblank_ticks.psg, hblank_ticks.fm);

            // 5. Controller 6-button idle timeout (resets step after 25 idle scanlines)
            self.bus.ports[0].tick_scanline();
            self.bus.ports[1].tick_scanline();
        }

        self.frame_index += 1;
        FrameGeometry {
            width,
            height,
            frame_index: self.frame_index,
        }
    }

    pub fn framebuffer_rgba(&self) -> &[u8] {
        &self.framebuffer[..(self.active_width * self.active_height * 4)]
    }

    pub fn framebuffer_crc32(&self) -> u32 {
        crc32_ieee(self.framebuffer_rgba())
    }

    pub fn drain_audio_i16(&mut self, out: &mut [i16]) -> usize {
        let count = out.len().min(self.audio_ring.len());
        for slot in out.iter_mut().take(count) {
            *slot = self.audio_ring.pop_front().unwrap_or(0);
        }
        count
    }

    pub fn save_state(&self) -> Result<Vec<u8>, GenEmuError> {
        let hdr = self.header.as_ref().ok_or(GenEmuError::NoRomLoaded)?;
        let mut p = Vec::with_capacity(WORK_RAM_BYTES + VRAM_BYTES + 1024);

        // Frame & MasterClock
        p.extend_from_slice(&self.frame_index.to_le_bytes());
        p.extend_from_slice(&self.clock.mclk_total.to_le_bytes());
        p.extend_from_slice(&self.clock.m68k_rem.to_le_bytes());
        p.extend_from_slice(&self.clock.z80_rem.to_le_bytes());
        p.extend_from_slice(&self.clock.fm_rem.to_le_bytes());
        p.extend_from_slice(&self.clock.psg_rem.to_le_bytes());

        // M68k state
        for r in self.cpu.d {
            p.extend_from_slice(&r.to_le_bytes());
        }
        for r in self.cpu.a {
            p.extend_from_slice(&r.to_le_bytes());
        }
        p.extend_from_slice(&self.cpu.usp.to_le_bytes());
        p.extend_from_slice(&self.cpu.ssp.to_le_bytes());
        p.extend_from_slice(&self.cpu.pc.to_le_bytes());
        p.extend_from_slice(&self.cpu.sr.to_le_bytes());
        p.push(self.cpu.pending_irq);
        p.push(u8::from(self.cpu.stopped));
        p.extend_from_slice(&self.cpu.cycles.to_le_bytes());

        // Work RAM
        p.extend_from_slice(self.bus.work_ram());

        // VDP state
        p.extend_from_slice(&self.bus.vdp.regs);
        p.extend_from_slice(&self.bus.vdp.vram);
        for c in self.bus.vdp.cram {
            p.extend_from_slice(&c.to_le_bytes());
        }
        for v in self.bus.vdp.vsram {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p.push(u8::from(self.bus.vdp.control_pending));
        p.push(self.bus.vdp.code);
        p.extend_from_slice(&self.bus.vdp.addr.to_le_bytes());
        p.push(u8::from(self.bus.vdp.dma_fill_pending));
        p.extend_from_slice(&self.bus.vdp.dma_stall_m68k_cycles.to_le_bytes());
        p.push(u8::from(self.bus.vdp.pal_mode));
        p.push(u8::from(self.bus.vdp.in_vblank));
        p.push(u8::from(self.bus.vdp.in_hblank));
        p.push(u8::from(self.bus.vdp.odd_frame));
        p.push(u8::from(self.bus.vdp.status_vint));
        p.push(u8::from(self.bus.vdp.status_soverflow));
        p.push(u8::from(self.bus.vdp.status_scollision));
        p.push(u8::from(self.bus.vdp.vint_irq_pending));
        p.push(u8::from(self.bus.vdp.hint_irq_pending));
        p.push(self.bus.vdp.hint_counter);

        // I/O Controller Ports
        for port in self.bus.ports {
            p.push(port.pad_type as u8);
            p.push(port.data_latch);
            p.push(port.ctrl);
            p.extend_from_slice(&port.buttons.to_le_bytes());
            p.push(port.step);
            p.push(port.timeout_lines);
        }

        // Z80 RAM + Bus Arbitration + Z80 CPU + PSG
        p.extend_from_slice(self.bus.z80_ram());
        p.push(u8::from(self.bus.z80_bus_req));
        p.push(u8::from(self.bus.z80_in_reset));
        p.extend_from_slice(&self.bus.z80_bank.to_le_bytes());

        p.extend_from_slice(&[
            self.z80.a,
            self.z80.f,
            self.z80.b,
            self.z80.c,
            self.z80.d,
            self.z80.e,
            self.z80.h,
            self.z80.l,
            self.z80.a_alt,
            self.z80.f_alt,
            self.z80.b_alt,
            self.z80.c_alt,
            self.z80.d_alt,
            self.z80.e_alt,
            self.z80.h_alt,
            self.z80.l_alt,
        ]);
        p.extend_from_slice(&self.z80.ix.to_le_bytes());
        p.extend_from_slice(&self.z80.iy.to_le_bytes());
        p.extend_from_slice(&self.z80.sp.to_le_bytes());
        p.extend_from_slice(&self.z80.pc.to_le_bytes());
        p.push(self.z80.i);
        p.push(self.z80.r);
        p.push(u8::from(self.z80.iff1));
        p.push(u8::from(self.z80.iff2));
        p.push(self.z80.im);
        p.push(u8::from(self.z80.halted));
        p.push(u8::from(self.z80.irq_line));
        p.push(u8::from(self.z80.ei_delay));
        p.extend_from_slice(&self.z80.cycles.to_le_bytes());

        for t in self.bus.psg.tone_reg {
            p.extend_from_slice(&t.to_le_bytes());
        }
        for c in self.bus.psg.tone_counter {
            p.extend_from_slice(&c.to_le_bytes());
        }
        for pol in self.bus.psg.tone_polarity {
            p.push(u8::from(pol));
        }
        p.extend_from_slice(&self.bus.psg.vol);
        p.push(self.bus.psg.noise_ctrl);
        p.extend_from_slice(&self.bus.psg.noise_counter.to_le_bytes());
        p.push(u8::from(self.bus.psg.noise_polarity));
        p.extend_from_slice(&self.bus.psg.lfsr.to_le_bytes());
        p.push(self.bus.psg.latched_chan);
        p.push(u8::from(self.bus.psg.latched_is_vol));

        let state_hdr = SaveStateHeader {
            version: SAVESTATE_VERSION,
            region: hdr.region,
            rom_crc32: hdr.crc32,
            payload_len: p.len() as u32,
            payload_crc32: crc32_ieee(&p),
        };
        Ok(state_hdr.encode(&p))
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), GenEmuError> {
        let hdr = self.header.as_ref().ok_or(GenEmuError::NoRomLoaded)?;
        let (_state_hdr, p) = SaveStateHeader::decode(data, hdr.crc32)?;
        let expected_len = 8
            + 8
            + 16
            + (8 * 4)
            + (8 * 4)
            + 12
            + 2
            + 2
            + 8
            + WORK_RAM_BYTES
            + VDP_REG_COUNT
            + VRAM_BYTES
            + (CRAM_WORDS * 2)
            + (VSRAM_WORDS * 2)
            + 19
            + 14
            + Z80_RAM_BYTES
            + 6
            + 40
            + 27;
        if p.len() != expected_len {
            return Err(GenEmuError::InvalidSaveState("unexpected payload size"));
        }

        let mut pos = 0usize;
        let read_u8 = |buf: &[u8], off: &mut usize| -> u8 {
            let v = buf[*off];
            *off += 1;
            v
        };
        let read_u16 = |buf: &[u8], off: &mut usize| -> u16 {
            let v = u16::from_le_bytes([buf[*off], buf[*off + 1]]);
            *off += 2;
            v
        };
        let read_u32 = |buf: &[u8], off: &mut usize| -> u32 {
            let v = u32::from_le_bytes([buf[*off], buf[*off + 1], buf[*off + 2], buf[*off + 3]]);
            *off += 4;
            v
        };
        let read_u64 = |buf: &[u8], off: &mut usize| -> u64 {
            let v = u64::from_le_bytes([
                buf[*off],
                buf[*off + 1],
                buf[*off + 2],
                buf[*off + 3],
                buf[*off + 4],
                buf[*off + 5],
                buf[*off + 6],
                buf[*off + 7],
            ]);
            *off += 8;
            v
        };

        // Decode into locals first so state mutation is atomic after full validation.
        let frame_index = read_u64(p, &mut pos);
        let clock = MasterClock {
            mclk_total: read_u64(p, &mut pos),
            m68k_rem: read_u32(p, &mut pos),
            z80_rem: read_u32(p, &mut pos),
            fm_rem: read_u32(p, &mut pos),
            psg_rem: read_u32(p, &mut pos),
        };
        let mut d = [0u32; 8];
        for r in &mut d {
            *r = read_u32(p, &mut pos);
        }
        let mut a = [0u32; 8];
        for r in &mut a {
            *r = read_u32(p, &mut pos);
        }
        let usp = read_u32(p, &mut pos);
        let ssp = read_u32(p, &mut pos);
        let pc = read_u32(p, &mut pos);
        let sr = read_u16(p, &mut pos);
        let pending_irq = read_u8(p, &mut pos);
        let stopped = read_u8(p, &mut pos) != 0;
        let cycles = read_u64(p, &mut pos);

        let work_ram_slice = &p[pos..pos + WORK_RAM_BYTES];
        pos += WORK_RAM_BYTES;

        let mut vdp_regs = [0u8; VDP_REG_COUNT];
        vdp_regs.copy_from_slice(&p[pos..pos + VDP_REG_COUNT]);
        pos += VDP_REG_COUNT;

        let vram_slice = &p[pos..pos + VRAM_BYTES];
        pos += VRAM_BYTES;

        let mut cram = [0u16; CRAM_WORDS];
        for c in &mut cram {
            *c = read_u16(p, &mut pos);
        }
        let mut vsram = [0u16; VSRAM_WORDS];
        for v in &mut vsram {
            *v = read_u16(p, &mut pos);
        }

        let control_pending = read_u8(p, &mut pos) != 0;
        let code = read_u8(p, &mut pos);
        let addr = read_u16(p, &mut pos);
        let dma_fill_pending = read_u8(p, &mut pos) != 0;
        let dma_stall = read_u32(p, &mut pos);
        let pal_mode = read_u8(p, &mut pos) != 0;
        let in_vblank = read_u8(p, &mut pos) != 0;
        let in_hblank = read_u8(p, &mut pos) != 0;
        let odd_frame = read_u8(p, &mut pos) != 0;
        let status_vint = read_u8(p, &mut pos) != 0;
        let status_soverflow = read_u8(p, &mut pos) != 0;
        let status_scollision = read_u8(p, &mut pos) != 0;
        let vint_irq_pending = read_u8(p, &mut pos) != 0;
        let hint_irq_pending = read_u8(p, &mut pos) != 0;
        let hint_counter = read_u8(p, &mut pos);

        let mut ports = [ControllerPort::default(); 2];
        for port in &mut ports {
            let pad_type = PadType::from_byte(read_u8(p, &mut pos))?;
            let data_latch = read_u8(p, &mut pos);
            let ctrl = read_u8(p, &mut pos);
            let buttons = read_u16(p, &mut pos);
            let step = read_u8(p, &mut pos);
            let timeout_lines = read_u8(p, &mut pos);
            *port = ControllerPort {
                pad_type,
                data_latch,
                ctrl,
                buttons,
                step,
                timeout_lines,
            };
        }

        let z80_ram_slice = &p[pos..pos + Z80_RAM_BYTES];
        pos += Z80_RAM_BYTES;
        let z80_bus_req = read_u8(p, &mut pos) != 0;
        let z80_in_reset = read_u8(p, &mut pos) != 0;
        let z80_bank = read_u32(p, &mut pos) & 0x1FF;

        let z80 = Z80 {
            a: read_u8(p, &mut pos),
            f: read_u8(p, &mut pos),
            b: read_u8(p, &mut pos),
            c: read_u8(p, &mut pos),
            d: read_u8(p, &mut pos),
            e: read_u8(p, &mut pos),
            h: read_u8(p, &mut pos),
            l: read_u8(p, &mut pos),
            a_alt: read_u8(p, &mut pos),
            f_alt: read_u8(p, &mut pos),
            b_alt: read_u8(p, &mut pos),
            c_alt: read_u8(p, &mut pos),
            d_alt: read_u8(p, &mut pos),
            e_alt: read_u8(p, &mut pos),
            h_alt: read_u8(p, &mut pos),
            l_alt: read_u8(p, &mut pos),
            ix: read_u16(p, &mut pos),
            iy: read_u16(p, &mut pos),
            sp: read_u16(p, &mut pos),
            pc: read_u16(p, &mut pos),
            i: read_u8(p, &mut pos),
            r: read_u8(p, &mut pos),
            iff1: read_u8(p, &mut pos) != 0,
            iff2: read_u8(p, &mut pos) != 0,
            im: read_u8(p, &mut pos),
            halted: read_u8(p, &mut pos) != 0,
            irq_line: read_u8(p, &mut pos) != 0,
            ei_delay: read_u8(p, &mut pos) != 0,
            cycles: read_u64(p, &mut pos),
        };

        let mut tone_reg = [0u16; 3];
        for t in &mut tone_reg {
            *t = read_u16(p, &mut pos);
        }
        let mut tone_counter = [0u16; 3];
        for c in &mut tone_counter {
            *c = read_u16(p, &mut pos);
        }
        let mut tone_polarity = [true; 3];
        for pol in &mut tone_polarity {
            *pol = read_u8(p, &mut pos) != 0;
        }
        let mut vol = [0x0Fu8; 4];
        for v in &mut vol {
            *v = read_u8(p, &mut pos);
        }
        let psg = audio::psg::Psg {
            tone_reg,
            tone_counter,
            tone_polarity,
            vol,
            noise_ctrl: read_u8(p, &mut pos),
            noise_counter: read_u16(p, &mut pos),
            noise_polarity: read_u8(p, &mut pos) != 0,
            lfsr: read_u16(p, &mut pos),
            latched_chan: read_u8(p, &mut pos),
            latched_is_vol: read_u8(p, &mut pos) != 0,
        };

        debug_assert_eq!(pos, expected_len);

        // Commit atomically
        self.frame_index = frame_index;
        self.clock = clock;
        self.cpu.d = d;
        self.cpu.a = a;
        self.cpu.usp = usp;
        self.cpu.ssp = ssp;
        self.cpu.pc = pc;
        self.cpu.sr = sr;
        self.cpu.pending_irq = pending_irq;
        self.cpu.stopped = stopped;
        self.cpu.cycles = cycles;
        self.bus.restore_work_ram(work_ram_slice);
        self.bus.vdp.regs = vdp_regs;
        self.bus.vdp.vram.copy_from_slice(vram_slice);
        self.bus.vdp.cram = cram;
        self.bus.vdp.vsram = vsram;
        self.bus.vdp.control_pending = control_pending;
        self.bus.vdp.code = code;
        self.bus.vdp.addr = addr;
        self.bus.vdp.dma_fill_pending = dma_fill_pending;
        self.bus.vdp.dma_stall_m68k_cycles = dma_stall;
        self.bus.vdp.pal_mode = pal_mode;
        self.bus.vdp.in_vblank = in_vblank;
        self.bus.vdp.in_hblank = in_hblank;
        self.bus.vdp.odd_frame = odd_frame;
        self.bus.vdp.status_vint = status_vint;
        self.bus.vdp.status_soverflow = status_soverflow;
        self.bus.vdp.status_scollision = status_scollision;
        self.bus.vdp.vint_irq_pending = vint_irq_pending;
        self.bus.vdp.hint_irq_pending = hint_irq_pending;
        self.bus.vdp.hint_counter = hint_counter;
        self.bus.ports = ports;
        self.bus.restore_z80_ram(z80_ram_slice);
        self.bus.z80_bus_req = z80_bus_req;
        self.bus.z80_in_reset = z80_in_reset;
        self.bus.z80_reset_pending = false;
        self.bus.z80_bank = z80_bank;
        self.z80 = z80;
        self.bus.psg = psg;
        self.pads[0].set(ports[0].buttons);
        self.pads[1].set(ports[1].buttons);
        self.active_width = self.bus.vdp.active_width();
        self.active_height = self.bus.vdp.active_height();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::buttons;

    fn make_test_rom(region_tag: &[u8]) -> Vec<u8> {
        let mut rom = rom::build_cleanroom_homebrew_rom();
        rom[0x100..0x10C].copy_from_slice(b"SEGA GENESIS");
        rom[0x10C..0x110].copy_from_slice(b"    ");
        rom[0x120..0x150].fill(b' ');
        rom[0x150..0x180].fill(b' ');
        rom[0x120..0x130].copy_from_slice(b"SOVEREIGN TEST  ");
        rom[0x150..0x160].copy_from_slice(b"SOVEREIGN TEST  ");
        rom[0x1F0..0x200].fill(b' ');
        rom[0x1F0..0x1F0 + region_tag.len()].copy_from_slice(region_tag);
        let csum = rom::compute_genesis_checksum(&rom);
        rom[0x18E..0x190].copy_from_slice(&csum.to_be_bytes());
        rom
    }

    #[test]
    fn parses_valid_rom_header_and_region() {
        let rom = make_test_rom(b"U");
        let hdr = RomHeader::parse(&rom).expect("valid rom");
        assert_eq!(hdr.console_name, "SEGA GENESIS");
        assert_eq!(hdr.overseas_title, "SOVEREIGN TEST");
        assert_eq!(hdr.region, Region::NtscU);
        assert_eq!(hdr.header_checksum, hdr.computed_checksum);
    }

    #[test]
    fn rejects_undersized_rom() {
        let tiny = vec![0u8; 128];
        assert_eq!(RomHeader::parse(&tiny), Err(GenEmuError::RomTooSmall(128)));
    }

    #[test]
    fn work_ram_mirrors_across_upper_68k_space() {
        let mut bus = MemoryBus::new();
        bus.write_u16_be(0xFF_0010, 0xABCD);
        assert_eq!(bus.read_u16_be(0xE0_0010), 0xABCD);
        assert_eq!(bus.read_u16_be(0xFF_0010), 0xABCD);
    }

    #[test]
    fn step_frame_is_deterministic_and_produces_audio() {
        let rom = make_test_rom(b"U");
        let mut a = GenEmu::new(44_100);
        let mut b = GenEmu::new(44_100);
        a.load_rom(&rom).unwrap();
        b.load_rom(&rom).unwrap();

        a.set_input(0, buttons::START | buttons::A);
        b.set_input(0, buttons::START | buttons::A);

        let ga = a.step_frame();
        let gb = b.step_frame();
        assert_eq!(ga, gb);
        assert_eq!(a.framebuffer_crc32(), b.framebuffer_crc32());

        let mut pcm = vec![0i16; 4096];
        let drained = a.drain_audio_i16(&mut pcm);
        assert_eq!(drained, 735 * 2);
    }

    #[test]
    fn homebrew_rom_boots_animates_120_frames_with_nonblank_golden_crc() {
        let rom = rom::build_cleanroom_homebrew_rom();
        let mut emu1 = GenEmu::new(44_100);
        let mut emu2 = GenEmu::new(44_100);
        emu1.load_rom(&rom).unwrap();
        emu2.load_rom(&rom).unwrap();

        let mut crc_frame1 = 0u32;
        for f in 0..120 {
            let g1 = emu1.step_frame();
            let g2 = emu2.step_frame();
            assert_eq!(g1, g2);
            assert_eq!(g1.width, 320);
            assert_eq!(g1.height, 224);
            if f == 0 {
                crc_frame1 = emu1.framebuffer_crc32();
            }
        }

        let crc_frame120 = emu1.framebuffer_crc32();
        assert_eq!(crc_frame120, emu2.framebuffer_crc32());
        // Verify V-Int fired across frames and animated the scene (frame 1 != frame 120)
        assert_ne!(crc_frame1, crc_frame120);
        assert!(emu1.bus.read_u16_be(0xFF_0000) >= 119);
        // Verify framebuffer is non-blank (contains multiple distinct RGB colors)
        let fb = emu1.framebuffer_rgba();
        let unique_r: std::collections::BTreeSet<u8> =
            fb.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
        assert!(
            unique_r.len() >= 4,
            "expected multi-color rendered frame, got {} distinct R channels",
            unique_r.len()
        );
    }

    #[test]
    fn savestate_round_trip_and_corruption_rejection() {
        let rom = make_test_rom(b"E");
        let mut emu = GenEmu::new(44_100);
        emu.load_rom(&rom).unwrap();
        emu.step_frame();
        emu.step_frame();

        let mut snapshot = emu.save_state().unwrap();
        emu.step_frame();
        assert_eq!(emu.frame_index, 3);

        emu.load_state(&snapshot).unwrap();
        assert_eq!(emu.frame_index, 2);

        // Corrupt a payload byte and confirm atomic rejection.
        let last = snapshot.len() - 1;
        snapshot[last] ^= 0xFF;
        assert!(matches!(
            emu.load_state(&snapshot),
            Err(GenEmuError::InvalidSaveState(_))
        ));
    }

    #[test]
    fn rejects_oversized_rom() {
        let huge = vec![0u8; rom::MAX_ROM_BYTES + 2];
        assert_eq!(
            RomHeader::parse(&huge),
            Err(GenEmuError::RomTooLarge(rom::MAX_ROM_BYTES + 2))
        );
    }

    #[test]
    fn rejects_interleaved_smd_rom() {
        let mut smd = vec![0u8; 512 + 16384];
        smd[8] = 0xAA;
        smd[9] = 0xBB;
        assert_eq!(
            RomHeader::parse(&smd),
            Err(GenEmuError::UnsupportedSmdFormat)
        );
    }

    #[test]
    fn odd_length_rom_zero_pads_last_word() {
        let mut rom = vec![0u8; 513];
        rom[512] = 0xAB;
        let mut bus = MemoryBus::new();
        bus.load_rom(&rom);
        assert_eq!(bus.read_u16_be(0x0200), 0xAB00);
        bus.write_u32_be(0xFF_0020, 0x1234_5678);
        assert_eq!(bus.read_u32_be(0xE0_0020), 0x1234_5678);
    }

    #[test]
    fn pal_region_emits_50hz_audio_samples() {
        let rom = make_test_rom(b"E");
        let mut emu = GenEmu::new(44_100);
        let hdr = emu.load_rom(&rom).unwrap();
        assert_eq!(hdr.region, Region::Pal);
        assert_eq!(hdr.region.scanlines(), 313);
        emu.step_frame();
        let mut pcm = vec![0i16; 4096];
        let drained = emu.drain_audio_i16(&mut pcm);
        assert!(
            (880 * 2..=892 * 2).contains(&drained),
            "unexpected PAL PCM count: {drained}"
        );
    }

    #[test]
    fn savestate_rejects_all_corruption_without_mutating_state() {
        let mut empty = GenEmu::new(44_100);
        assert_eq!(empty.save_state(), Err(GenEmuError::NoRomLoaded));
        assert_eq!(empty.load_state(&[]), Err(GenEmuError::NoRomLoaded));

        let rom = make_test_rom(b"U");
        let mut emu = GenEmu::new(44_100);
        emu.load_rom(&rom).unwrap();
        emu.step_frame();
        let valid = emu.save_state().unwrap();

        emu.step_frame();
        emu.bus.write_u16_be(0xFF_0000, 0xCAFE);
        let expected_frame = emu.frame_index;

        let mut bad_magic = valid.clone();
        bad_magic[0] = b'X';

        let mut bad_ver = valid.clone();
        bad_ver[4] = 99;

        let mut bad_region = valid.clone();
        bad_region[8] = 9;

        let mut bad_rom_crc = valid.clone();
        bad_rom_crc[12] ^= 0xFF;

        let mut bad_len = valid.clone();
        bad_len[16] ^= 0x01;

        let mut bad_payload = valid.clone();
        let last = bad_payload.len() - 1;
        bad_payload[last] ^= 0x55;

        let cases: &[&[u8]] = &[
            &valid[..10],
            &bad_magic,
            &bad_ver,
            &bad_region,
            &bad_rom_crc,
            &bad_len,
            &bad_payload,
        ];
        for case in cases {
            assert!(
                matches!(emu.load_state(case), Err(GenEmuError::InvalidSaveState(_))),
                "expected InvalidSaveState rejection"
            );
            assert_eq!(emu.frame_index, expected_frame);
            assert_eq!(emu.bus.read_u16_be(0xFF_0000), 0xCAFE);
        }
    }

    #[test]
    fn io_bus_version_register_and_6button_port_word_mirroring() {
        let mut bus = MemoryBus::new();
        bus.region = Region::NtscJ;
        assert_eq!(bus.read_u8(0xA1_0001), 0x20);
        assert_eq!(bus.read_u16_be(0xA1_0000), 0x2020);
        bus.region = Region::NtscU;
        assert_eq!(bus.read_u8(0xA1_0001), 0xA0);
        bus.region = Region::Pal;
        assert_eq!(bus.read_u8(0xA1_0001), 0xE0);

        bus.ports[0].set_buttons(buttons::MODE | buttons::Y);
        bus.write_u16_be(0xA1_0008, 0x0040);
        bus.write_u16_be(0xA1_0002, 0x0040);
        bus.write_u16_be(0xA1_0002, 0x0000);
        bus.write_u16_be(0xA1_0002, 0x0040);
        bus.write_u16_be(0xA1_0002, 0x0000);
        bus.write_u16_be(0xA1_0002, 0x0040);
        bus.write_u16_be(0xA1_0002, 0x0000);
        assert_eq!(bus.read_u8(0xA1_0003) & 0x0F, 0x00);
        bus.write_u16_be(0xA1_0002, 0x0040);
        assert_eq!(bus.read_u8(0xA1_0003) & 0x0F, 0x05);
    }

    #[test]
    fn z80_bus_arbitration_bank_register_and_work_ram_masking() {
        let mut rom = make_test_rom(b"U");
        rom[0x00_8000 % 4096] = 0x55; // low bank
        let mut bus = MemoryBus::new();
        bus.load_rom(&rom);

        // Initially Z80 is in reset and 68k does not own BUSREQ -> Z80 RAM reads return 0xFF
        assert!(!bus.z80_bus_granted());
        assert_eq!(bus.read_u8(0xA0_0000), 0xFF);
        assert_eq!(bus.read_u8(0xA1_1100), 0x01);

        // Classic Genesis boot sequence: assert BUSREQ and release RESET
        bus.write_u16_be(0xA1_1100, 0x0100);
        bus.write_u16_be(0xA1_1200, 0x0100);
        assert!(bus.z80_bus_granted());
        assert_eq!(bus.read_u8(0xA1_1100), 0x00);

        // 68k can now load Z80 RAM and verify 8 KB mirroring (0xA00000 == 0xA02000)
        bus.write_u8(0xA0_0000, 0x3E);
        bus.write_u8(0xA0_0001, 0x42);
        assert_eq!(bus.read_u8(0xA0_2000), 0x3E);
        assert_eq!(bus.read_u8(0xA0_2001), 0x42);

        // Shift 9-bit bank register to 0x1C0 (0xE00000 >> 15 -> 68k Work RAM!)
        bus.write_u8(0xFF_0000, 0x99);
        for bit in 0..9 {
            let b = ((0x1C0u32 >> bit) & 1) as u8;
            bus.z80_write(0x6000, b);
        }
        assert_eq!(bus.z80_bank, 0x1C0);
        // Hardware invariant: Z80 reads from 68k Work RAM return 0xFF!
        assert_eq!(bus.z80_read(0x8000), 0xFF);

        // Bank 0 reads 68k ROM 0x000000..0x007FFF cleanly
        for _ in 0..9 {
            bus.z80_write(0x6000, 0);
        }
        assert_eq!(bus.z80_bank, 0);
        assert_eq!(bus.z80_read(0x8100), b'S');
    }

    #[test]
    fn z80_reset_also_resets_ym2612_state() {
        let mut bus = MemoryBus::new();
        bus.write_u16_be(0xA1_1100, 0x0100);
        bus.write_u16_be(0xA1_1200, 0x0100);
        bus.write_u8(0xA0_4000, 0x2B);
        bus.write_u8(0xA0_4001, 0x80);
        bus.write_u8(0xA0_4000, 0x2A);
        bus.write_u8(0xA0_4001, 0xFF);
        assert!(bus.ym2612.dac_enabled);
        assert_eq!(bus.ym2612.dac_sample, 0xFF);

        bus.write_u16_be(0xA1_1200, 0x0000);
        assert!(!bus.ym2612.dac_enabled);
        assert_eq!(bus.ym2612.dac_sample, 0x80);
    }
}
