#![forbid(unsafe_code)]
//! Sovereign GenEmu — Zero-dependency clean-room Sega Genesis (Mega Drive) core.

pub mod audio;
pub mod bus;
pub mod clock;
pub mod cpu_m68k;
pub mod input;
pub mod replay;
pub mod rom;
pub mod savestate;
pub mod vdp;

use audio::resampler::AudioResampler;
use audio::z80::Z80;
use audio::GenesisZ80Bus;
use bus::MemoryBus;
use clock::{MasterClock, MCLK_ACTIVE_WINDOW, MCLK_HBLANK_WINDOW, NTSC_MCLK_HZ};
use cpu_m68k::M68k;
use input::{PadState, PadType};
use rom::{crc32_ieee, Region, RomHeader};
use savestate::{EmulatorSnapshot, SaveStateHeader, SAVESTATE_VERSION};
use std::collections::VecDeque;
use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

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

/// Writes battery SRAM (`.srm`) atomically using a sibling temp file, `sync_all()`, and rename (`AGENTS.md` Rule 6).
pub fn save_sram_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("srm.tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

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
        self.bus.configure_cartridge(&parsed);
        self.header = Some(parsed.clone());
        self.reset(true);
        Ok(parsed)
    }

    pub fn header(&self) -> Option<&RomHeader> {
        self.header.as_ref()
    }

    pub fn sram(&self) -> &[u8] {
        self.bus.sram()
    }

    pub fn load_sram(&mut self, data: &[u8]) {
        self.bus.load_sram(data);
    }

    pub fn take_sram_if_dirty(&mut self) -> Option<Vec<u8>> {
        self.bus.take_sram_if_dirty()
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

            // 5. Controller 6-button idle timeout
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
        let snapshot = EmulatorSnapshot {
            frame_index: self.frame_index,
            active_width: self.active_width,
            active_height: self.active_height,
            clock: self.clock,
            cpu: self.cpu.clone(),
            work_ram: self.bus.work_ram().to_vec(),
            z80_ram: self.bus.z80_ram().to_vec(),
            z80_bus_req: self.bus.z80_bus_req,
            z80_in_reset: self.bus.z80_in_reset,
            z80_bank: self.bus.z80_bank,
            sram: self.bus.sram().to_vec(),
            sram_ctrl: self.bus.sram_ctrl,
            sram_dirty: self.bus.sram_dirty,
            ssf2_banks: self.bus.ssf2_banks,
            exp_data: self.bus.exp_data,
            exp_ctrl: self.bus.exp_ctrl,
            io_serial: self.bus.io_serial,
            vdp: self.bus.vdp.clone(),
            z80: self.z80.clone(),
            psg: self.bus.psg.clone(),
            ym2612: self.bus.ym2612.clone(),
            resampler: self.resampler,
            ports: self.bus.ports,
        };
        let payload = snapshot.encode();
        let state_hdr = SaveStateHeader {
            version: SAVESTATE_VERSION,
            region: hdr.region,
            rom_crc32: hdr.crc32,
            payload_len: payload.len() as u32,
            payload_crc32: crc32_ieee(&payload),
        };
        Ok(state_hdr.encode(&payload))
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), GenEmuError> {
        let hdr = self.header.as_ref().ok_or(GenEmuError::NoRomLoaded)?;
        let (_state_hdr, payload) = SaveStateHeader::decode(data, hdr.crc32)?;

        // Decode and validate ENTIRE snapshot into a temporary struct before mutating `self`.
        let snap = EmulatorSnapshot::decode(payload)?;

        self.frame_index = snap.frame_index;
        self.active_width = snap.active_width;
        self.active_height = snap.active_height;
        self.clock = snap.clock;
        self.cpu = snap.cpu;
        self.bus.restore_work_ram(&snap.work_ram);
        self.bus.restore_z80_ram(&snap.z80_ram);
        self.bus.z80_bus_req = snap.z80_bus_req;
        self.bus.z80_in_reset = snap.z80_in_reset;
        self.bus.z80_reset_pending = false;
        self.bus.z80_bank = snap.z80_bank;
        self.bus.restore_sram_snapshot(snap.sram);
        self.bus.sram_ctrl = snap.sram_ctrl;
        self.bus.sram_dirty = snap.sram_dirty;
        self.bus.ssf2_banks = snap.ssf2_banks;
        self.bus.exp_data = snap.exp_data;
        self.bus.exp_ctrl = snap.exp_ctrl;
        self.bus.io_serial = snap.io_serial;
        self.bus.vdp = snap.vdp;
        self.z80 = snap.z80;
        self.bus.psg = snap.psg;
        self.bus.ym2612 = snap.ym2612;
        self.resampler = snap.resampler;
        self.bus.ports = snap.ports;
        self.pads[0].set(snap.ports[0].buttons);
        self.pads[1].set(snap.ports[1].buttons);
        self.audio_ring.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::buttons;
    use crate::rom::SramMode;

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
        assert_ne!(crc_frame1, crc_frame120);
        assert!(emu1.bus.read_u16_be(0xFF_0000) >= 119);
        let fb = emu1.framebuffer_rgba();
        let unique_r: std::collections::BTreeSet<u8> =
            fb.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
        assert!(unique_r.len() >= 4);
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

        let last = snapshot.len() - 1;
        snapshot[last] ^= 0xFF;
        assert!(matches!(
            emu.load_state(&snapshot),
            Err(GenEmuError::InvalidSaveState(_))
        ));
    }

    #[test]
    fn g5_savestate_determinism_step60_save_step60_matches_load_step60_video_and_audio() {
        let rom = rom::build_cleanroom_homebrew_rom();
        let mut emu = GenEmu::new(44_100);
        emu.load_rom(&rom).unwrap();

        // Exercise YM2612 FM + PSG actively during the run to prove audio state serialization too!
        emu.bus.write_u16_be(0xA1_1100, 0x0100);
        emu.bus.write_u16_be(0xA1_1200, 0x0100);
        emu.bus.ym2612.write_port(0, 0x30);
        emu.bus.ym2612.write_port(1, 0x01);
        emu.bus.ym2612.write_port(0, 0x40);
        emu.bus.ym2612.write_port(1, 0x10);
        emu.bus.ym2612.write_port(0, 0x50);
        emu.bus.ym2612.write_port(1, 0x1F);
        emu.bus.ym2612.write_port(0, 0xB0);
        emu.bus.ym2612.write_port(1, 0x07);
        emu.bus.ym2612.write_port(0, 0xA4);
        emu.bus.ym2612.write_port(1, 0x22);
        emu.bus.ym2612.write_port(0, 0xA0);
        emu.bus.ym2612.write_port(1, 0x69);
        emu.bus.ym2612.write_port(0, 0x28);
        emu.bus.ym2612.write_port(1, 0xF0);
        emu.bus.psg.write(0x88);
        emu.bus.psg.write(0x03);
        emu.bus.psg.write(0x93);

        let mut scratch = vec![0i16; 4096];
        for _ in 0..60 {
            emu.step_frame();
            emu.drain_audio_i16(&mut scratch);
        }

        let snapshot = emu.save_state().unwrap();

        let mut audio_a = Vec::new();
        for _ in 0..60 {
            emu.step_frame();
            let n = emu.drain_audio_i16(&mut scratch);
            for &s in &scratch[..n] {
                audio_a.extend_from_slice(&s.to_le_bytes());
            }
        }
        let fb_crc_a = emu.framebuffer_crc32();
        let audio_crc_a = crc32_ieee(&audio_a);
        assert_ne!(audio_crc_a, 0);

        // Reload snapshot and replay 60 frames -> MUST produce bit-identical Video & Audio CRC32!
        emu.load_state(&snapshot).unwrap();
        let mut audio_b = Vec::new();
        for _ in 0..60 {
            emu.step_frame();
            let n = emu.drain_audio_i16(&mut scratch);
            for &s in &scratch[..n] {
                audio_b.extend_from_slice(&s.to_le_bytes());
            }
        }
        let fb_crc_b = emu.framebuffer_crc32();
        let audio_crc_b = crc32_ieee(&audio_b);

        assert_eq!(
            fb_crc_a, fb_crc_b,
            "G5 video CRC32 diverged after load_state"
        );
        assert_eq!(
            audio_crc_a, audio_crc_b,
            "G5 audio CRC32 diverged after load_state"
        );
    }

    #[test]
    fn cartridge_sram_odd_even_word16_modes_dirty_tracking_and_atomic_file() {
        for &(mode_byte, expected_mode, test_addr, other_addr) in &[
            (0xF8u8, SramMode::OddOnly, 0x20_0001u32, 0x20_0000u32),
            (0xF0u8, SramMode::EvenOnly, 0x20_0000u32, 0x20_0001u32),
            (0xE0u8, SramMode::Word16, 0x20_0002u32, 0x20_0003u32),
        ] {
            let mut rom = make_test_rom(b"U");
            rom[0x1B0] = b'R';
            rom[0x1B1] = b'A';
            rom[0x1B2] = mode_byte;
            rom[0x1B4..0x1B8].copy_from_slice(&0x0020_0000u32.to_be_bytes());
            rom[0x1B8..0x1BC].copy_from_slice(&0x0020_3FFFu32.to_be_bytes());

            let mut emu = GenEmu::new(44_100);
            let hdr = emu.load_rom(&rom).unwrap();
            assert!(hdr.sram_enabled);
            assert_eq!(hdr.sram_mode, expected_mode);
            assert!(emu.take_sram_if_dirty().is_none());

            // Write SRAM byte and verify dirty tracking
            emu.bus.write_u8(test_addr, 0x5A);
            assert_eq!(emu.bus.read_u8(test_addr), 0x5A);
            if expected_mode != SramMode::Word16 {
                // Opposite lane is unmapped (reads 0xFF)
                assert_eq!(emu.bus.read_u8(other_addr), 0xFF);
            }

            // Enable write-protect via 0xA130F1 bit 1 -> writes ignored
            emu.bus.write_u8(0xA1_30F1, 0x03);
            emu.bus.write_u8(test_addr, 0x99);
            assert_eq!(emu.bus.read_u8(test_addr), 0x5A);

            // take_sram_if_dirty returns bytes once and clears dirty flag
            let dirty_bytes = emu.take_sram_if_dirty().expect("sram must be dirty");
            assert!(emu.take_sram_if_dirty().is_none());

            // Verify atomic persistence into OS temp dir and clean up
            let tmp_path = std::env::temp_dir().join(format!(
                "sovereign_genemu_sram_test_{mode_byte}_{}.tmp_srm",
                std::process::id()
            ));
            save_sram_atomic(&tmp_path, &dirty_bytes).expect("atomic sram write");
            let loaded = fs::read(&tmp_path).expect("read sram");
            assert_eq!(loaded, dirty_bytes);
            let _ = fs::remove_file(&tmp_path);
        }
    }

    #[test]
    fn ssf2_mapper_keeps_bank0_fixed_and_remaps_banks_1_to_7() {
        // 5 MB synthetic ROM (10 x 512 KB banks) where byte 0 of bank `k` equals `k as u8`
        let mut rom = vec![0u8; 5 * 1024 * 1024];
        rom[0x100..0x10C].copy_from_slice(b"SEGA GENESIS");
        rom[0x1F0] = b'U';
        for bank in 0..10usize {
            rom[bank * 0x8_0000 + 0x200] = (0xA0 + bank) as u8;
        }
        let mut bus = MemoryBus::new();
        bus.load_rom(&rom);

        assert_eq!(bus.read_u8(0x00_0200), 0xA0); // Bank 0
        assert_eq!(bus.read_u8(0x08_0200), 0xA1); // Slot 1 -> default Bank 1
        assert_eq!(bus.read_u8(0x38_0200), 0xA7); // Slot 7 -> default Bank 7

        // Remap Slot 1 (`0xA130F3`) -> Bank 8, Slot 7 (`0xA130FF`) -> Bank 9
        bus.write_u8(0xA1_30F3, 8);
        bus.write_u8(0xA1_30FF, 9);
        assert_eq!(bus.read_u8(0x00_0200), 0xA0); // Bank 0 stays fixed!
        assert_eq!(bus.read_u8(0x08_0200), 0xA8);
        assert_eq!(bus.read_u8(0x38_0200), 0xA9);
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
        rom[0x00_8000 % 4096] = 0x55;
        let mut bus = MemoryBus::new();
        bus.load_rom(&rom);

        assert!(!bus.z80_bus_granted());
        assert_eq!(bus.read_u8(0xA0_0000), 0xFF);
        assert_eq!(bus.read_u8(0xA1_1100), 0x01);

        bus.write_u16_be(0xA1_1100, 0x0100);
        bus.write_u16_be(0xA1_1200, 0x0100);
        assert!(bus.z80_bus_granted());
        assert_eq!(bus.read_u8(0xA1_1100), 0x00);

        bus.write_u8(0xA0_0000, 0x3E);
        bus.write_u8(0xA0_0001, 0x42);
        assert_eq!(bus.read_u8(0xA0_2000), 0x3E);
        assert_eq!(bus.read_u8(0xA0_2001), 0x42);

        bus.write_u8(0xFF_0000, 0x99);
        for bit in 0..9 {
            let b = ((0x1C0u32 >> bit) & 1) as u8;
            bus.z80_write(0x6000, b);
        }
        assert_eq!(bus.z80_bank, 0x1C0);
        assert_eq!(bus.z80_read(0x8000), 0xFF);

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
