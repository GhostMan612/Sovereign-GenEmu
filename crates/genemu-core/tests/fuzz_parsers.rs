//! Deterministic 10,500-case fuzz corpus for ROM, `SGEN` save state, and `SGMV` replay parsers
//! (`WO-012`). Guarantees zero panics and zero live-state mutation on malformed/corrupt inputs.

use genemu_core::replay::{SgmvReplay, SGMV_MAGIC};
use genemu_core::rom::{build_cleanroom_homebrew_rom, crc32_ieee, Region, RomHeader};
use genemu_core::savestate::{SaveStateHeader, SAVESTATE_HEADER_BYTES, SAVESTATE_VERSION};
use genemu_core::{GenEmu, DEFAULT_SAMPLE_RATE_HZ};

struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn next_usize(&mut self, max_exclusive: usize) -> usize {
        (self.next_u64() as usize) % max_exclusive.max(1)
    }

    fn fill_bytes(&mut self, buf: &mut [u8]) {
        for b in buf.iter_mut() {
            *b = self.next_u64() as u8;
        }
    }
}

#[test]
fn fuzz_rom_savestate_and_replay_parsers_10500_inputs_zero_panics() {
    let mut rng = XorShift64::new(0x5076_E4E1_6E30_2026);
    let demo_rom = build_cleanroom_homebrew_rom();
    let demo_hdr = RomHeader::parse(&demo_rom).expect("clean-room demo header parses");

    // 1. 3,000 random/truncated/malformed RomHeader::parse inputs
    let mut buf = Vec::with_capacity(2048);
    for i in 0..3_000usize {
        let len = match i % 10 {
            0 => 0,
            1 => rng.next_usize(512),
            2 => 512,
            3 => 513,
            4 => 512 + rng.next_usize(1536),
            _ => rng.next_usize(2048),
        };
        buf.resize(len, 0);
        rng.fill_bytes(&mut buf);
        if i % 5 == 0 && buf.len() >= 512 {
            // Inject Sega magic or SMD markers to exercise deep parsing branches
            buf[0x100..0x104].copy_from_slice(b"SEGA");
            if i % 15 == 0 {
                buf[0x1B0..0x1B2].copy_from_slice(b"RA");
            }
            if i % 25 == 0 {
                buf[8] = 0xAA;
                buf[9] = 0xBB;
                buf[10] = 0x06;
            }
        }
        let _ = RomHeader::parse(&buf);
    }

    // 2. 2,500 malformed GenEmu::load_rom inputs (incl. RA SRAM header wrap regression)
    let mut rom_emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
    // Explicit regression for 24-bit SRAM wrap underflow (sram_start=0x0030_0000, sram_end=0x0120_0000)
    let mut wrap_rom = demo_rom.clone();
    wrap_rom[0x1B0..0x1B4].copy_from_slice(&[b'R', b'A', 0xF8, 0x20]);
    wrap_rom[0x1B4..0x1B8].copy_from_slice(&0x0030_0000u32.to_be_bytes());
    wrap_rom[0x1B8..0x1BC].copy_from_slice(&0x0120_0000u32.to_be_bytes());
    let _ = rom_emu.load_rom(&wrap_rom);

    for i in 0..2_500usize {
        let len = match i % 8 {
            0 => 0,
            1 => rng.next_usize(512),
            2 => 512 + rng.next_usize(1024),
            3 => 513 + rng.next_usize(255),
            _ => rng.next_usize(1536),
        };
        buf.resize(len, 0);
        rng.fill_bytes(&mut buf);
        if i % 5 == 0 && buf.len() >= 512 {
            // Exercise RA SRAM configuration with arbitrary 32-bit start/end addresses
            buf[0x100..0x104].copy_from_slice(b"SEGA");
            buf[0x1B0..0x1B2].copy_from_slice(b"RA");
        }
        if i % 7 == 0 && buf.len() >= 1024 {
            // Interleaved SMD signature (must be rejected cleanly)
            buf[8] = 0xAA;
            buf[9] = 0xBB;
            buf[10] = 0x06;
        }
        let _ = rom_emu.load_rom(&buf);
    }

    // Establish golden live emulator reference at frame 10 -> frame 20
    let mut emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
    emu.load_rom(&demo_rom).expect("load demo");
    for _ in 0..10 {
        emu.step_frame();
    }
    let valid_state = emu.save_state().expect("valid state");
    let mut reference = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
    reference.load_rom(&demo_rom).expect("load demo ref");
    reference
        .load_state(&valid_state)
        .expect("load valid state into ref");
    for _ in 0..10 {
        reference.step_frame();
    }
    let expected_crc_after_10 = reference.framebuffer_crc32();

    // 3. 3,000 malformed/corrupted SGEN save states against live `emu` (must all reject cleanly
    //    without mutating live emulator state)
    let mut rejected = 0usize;
    for i in 0..3_000usize {
        let mut corrupt = match i % 5 {
            0 => {
                // Pure random bytes
                let len = rng.next_usize(1024);
                let mut v = vec![0u8; len];
                rng.fill_bytes(&mut v);
                v
            }
            1 => {
                // Valid SGEN snapshot with 1 random bit flipped
                let mut v = valid_state.clone();
                let idx = rng.next_usize(v.len());
                v[idx] ^= 1u8 << (rng.next_usize(8));
                v
            }
            2 => {
                // Truncated valid SGEN snapshot
                let cut = rng.next_usize(valid_state.len().saturating_sub(1).max(1));
                valid_state[..cut].to_vec()
            }
            3 => {
                // Valid SGEN header with forged payload length / version / CRC
                let mut v = valid_state.clone();
                let field_off = (i % 6) * 4;
                let mut r = [0u8; 4];
                rng.fill_bytes(&mut r);
                if field_off + 4 <= v.len() {
                    v[field_off..field_off + 4].copy_from_slice(&r);
                }
                v
            }
            _ => {
                // Appended trailing garbage
                let mut v = valid_state.clone();
                v.push(0xFF);
                v
            }
        };

        // Ensure we don't accidentally pass an unmodified valid snapshot
        if corrupt == valid_state {
            corrupt[0] ^= 0xFF;
        }
        assert!(
            emu.load_state(&corrupt).is_err(),
            "corrupted save state #{i} must be rejected"
        );
        rejected += 1;
    }
    assert_eq!(rejected, 3_000);

    // Live emulator state MUST be completely unmutated after 3,000 rejected loads
    for _ in 0..10 {
        emu.step_frame();
    }
    assert_eq!(
        emu.framebuffer_crc32(),
        expected_crc_after_10,
        "live emulator CRC drifted after rejecting 3,000 corrupt SGEN states"
    );

    // 3b. 2,000 VALID-CRC crafted SGEN payloads exercising EmulatorSnapshot::decode() directly
    //     (including targeted mutations to PSG, YM2612, VDP, and AudioResampler tail fields).
    let base_payload = &valid_state[SAVESTATE_HEADER_BYTES..];
    let mut decode_emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
    decode_emu
        .load_rom(&demo_rom)
        .expect("load demo for decode fuzz");
    let mut stepped_valid_mutants = 0usize;
    for i in 0..2_000usize {
        let payload = match i % 4 {
            0 => {
                // Random-length random payload with valid SGEN header + valid CRC32
                let len = rng.next_usize(512);
                let mut v = vec![0u8; len];
                rng.fill_bytes(&mut v);
                v
            }
            1 => {
                // Mutate tail bytes (PSG, YM2612, Resampler, ControllerPorts live in the last 1600 B)
                let mut v = base_payload.to_vec();
                let tail_start = v.len().saturating_sub(1600);
                for _ in 0..8 {
                    let idx = tail_start + rng.next_usize(v.len() - tail_start);
                    v[idx] = rng.next_u64() as u8;
                }
                v
            }
            2 => {
                // Corrupt the AudioResampler region (explicit mclk_hz=0/1 DoS test)
                let mut v = base_payload.to_vec();
                let start = v.len().saturating_sub(80);
                let end = v.len().saturating_sub(12);
                let fill = if i % 8 == 2 { 0u8 } else { 1u8 };
                for b in &mut v[start..end] {
                    *b = fill;
                }
                v
            }
            _ => {
                // Truncated valid payload with matching CRC32
                let cut = rng.next_usize(base_payload.len().saturating_sub(1).max(1));
                base_payload[..cut].to_vec()
            }
        };

        let hdr = SaveStateHeader {
            version: SAVESTATE_VERSION,
            region: Region::NtscU,
            rom_crc32: demo_hdr.crc32,
            payload_len: payload.len() as u32,
            payload_crc32: crc32_ieee(&payload),
        };
        let forged = hdr.encode(&payload);
        assert_eq!(
            crc32_ieee(&forged[SAVESTATE_HEADER_BYTES..]),
            hdr.payload_crc32
        );

        if decode_emu.load_state(&forged).is_ok() && stepped_valid_mutants < 16 {
            // Stepping any accepted valid-CRC mutated state MUST NOT panic or infinite-loop.
            decode_emu.step_frame();
            stepped_valid_mutants += 1;
        }
    }

    // 4. 2,000 malformed/random/truncated SGMV replay inputs
    let valid_replay =
        SgmvReplay::new(demo_hdr.crc32, Region::NtscU, vec![(0x0080, 0); 12]).encode();
    for i in 0..2_000usize {
        let input = match i % 4 {
            0 => {
                let len = rng.next_usize(256);
                let mut v = vec![0u8; len];
                rng.fill_bytes(&mut v);
                v
            }
            1 => {
                let mut v = valid_replay.clone();
                let idx = rng.next_usize(v.len());
                v[idx] ^= 1u8 << rng.next_usize(8);
                v
            }
            2 => {
                let cut = rng.next_usize(valid_replay.len());
                valid_replay[..cut].to_vec()
            }
            _ => {
                let mut v = vec![0u8; 16 + rng.next_usize(64)];
                rng.fill_bytes(&mut v);
                v[0..4].copy_from_slice(&SGMV_MAGIC);
                v[4..8].copy_from_slice(&1u32.to_le_bytes());
                v[8..12].copy_from_slice(&demo_hdr.crc32.to_le_bytes());
                v
            }
        };
        let _ = SgmvReplay::decode(&input, demo_hdr.crc32);
    }
}
