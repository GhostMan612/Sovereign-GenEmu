#![forbid(unsafe_code)]
//! Sovereign GenEmu — Zero-dependency clean-room Sega Genesis (Mega Drive) core.

pub mod bus;
pub mod cpu_m68k;
pub mod input;
pub mod rom;
pub mod savestate;
pub mod vdp;

use bus::{MemoryBus, WORK_RAM_BYTES};
use input::PadState;
use rom::{crc32_ieee, Region, RomHeader};
use savestate::{SaveStateHeader, SAVESTATE_VERSION};
use std::collections::VecDeque;
use std::fmt;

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
    bus: MemoryBus,
    pads: [PadState; 2],
    frame_index: u64,
    framebuffer: Vec<u8>,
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
            bus: MemoryBus::new(),
            pads: [PadState::default(); 2],
            frame_index: 0,
            framebuffer: vec![0u8; MAX_FRAME_WIDTH * MAX_FRAME_HEIGHT * 4],
            audio_ring: VecDeque::with_capacity(8192),
        }
    }

    pub fn load_rom(&mut self, rom_bytes: &[u8]) -> Result<RomHeader, GenEmuError> {
        let parsed = RomHeader::parse(rom_bytes)?;
        self.bus.load_rom(rom_bytes);
        self.header = Some(parsed.clone());
        self.reset(true);
        Ok(parsed)
    }

    pub fn header(&self) -> Option<&RomHeader> {
        self.header.as_ref()
    }

    pub fn reset(&mut self, hard: bool) {
        self.frame_index = 0;
        self.audio_ring.clear();
        self.framebuffer.fill(0);
        if hard {
            self.bus.clear_ram();
        }
    }

    pub fn set_input(&mut self, port: usize, buttons: u16) {
        if let Some(pad) = self.pads.get_mut(port) {
            pad.set(buttons);
        }
    }

    /// Advances one deterministic frame.
    /// Phase 0 / WO-001 seed implementation renders a deterministic diagnostic pattern
    /// and emits frame-accurate silent stereo PCM samples until WO-002/003/005 land.
    pub fn step_frame(&mut self) -> FrameGeometry {
        let width = DEFAULT_ACTIVE_WIDTH;
        let height = DEFAULT_ACTIVE_HEIGHT;
        let region = self
            .header
            .as_ref()
            .map(|h| h.region)
            .unwrap_or(Region::NtscU);

        let seed = (self.frame_index as u8).wrapping_add((self.pads[0].bits() & 0xFF) as u8);
        for y in 0..height {
            for x in 0..width {
                let idx = (y * width + x) * 4;
                self.framebuffer[idx] = (x as u8).wrapping_add(seed);
                self.framebuffer[idx + 1] = y as u8;
                self.framebuffer[idx + 2] = 0x20;
                self.framebuffer[idx + 3] = 0xFF;
            }
        }

        let samples_per_frame = (f64::from(self.sample_rate) / region.fps()).round() as usize;
        for _ in 0..(samples_per_frame * 2) {
            self.audio_ring.push_back(0i16);
        }

        self.frame_index += 1;
        FrameGeometry {
            width,
            height,
            frame_index: self.frame_index,
        }
    }

    pub fn framebuffer_rgba(&self) -> &[u8] {
        &self.framebuffer[..(DEFAULT_ACTIVE_WIDTH * DEFAULT_ACTIVE_HEIGHT * 4)]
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
        let mut payload = Vec::with_capacity(8 + WORK_RAM_BYTES);
        payload.extend_from_slice(&self.frame_index.to_le_bytes());
        payload.extend_from_slice(self.bus.work_ram());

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
        if payload.len() != 8 + WORK_RAM_BYTES {
            return Err(GenEmuError::InvalidSaveState("unexpected payload size"));
        }
        let frame_index = u64::from_le_bytes([
            payload[0], payload[1], payload[2], payload[3], payload[4], payload[5], payload[6],
            payload[7],
        ]);
        self.frame_index = frame_index;
        self.bus.restore_work_ram(&payload[8..]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::buttons;

    fn make_test_rom(region_tag: &[u8]) -> Vec<u8> {
        let mut rom = vec![0u8; 4096];
        rom[0x100..0x10C].copy_from_slice(b"SEGA GENESIS");
        rom[0x120..0x130].copy_from_slice(b"SOVEREIGN TEST  ");
        rom[0x150..0x160].copy_from_slice(b"SOVEREIGN TEST  ");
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
        assert_eq!(emu.drain_audio_i16(&mut pcm), 882 * 2);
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
}
