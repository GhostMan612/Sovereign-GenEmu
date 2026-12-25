//! Headless verification runner for Sovereign GenEmu.

use genemu_core::{GenEmu, DEFAULT_SAMPLE_RATE_HZ};
use std::env;
use std::fs;
use std::process;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage:");
        eprintln!("  genemu-cli --info <rom_path>");
        eprintln!("  genemu-cli --headless <frames> <rom_path>");
        process::exit(2);
    }

    match args[1].as_str() {
        "--info" => {
            let rom = read_rom(&args[2]);
            let mut emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
            match emu.load_rom(&rom) {
                Ok(hdr) => {
                    println!("Console:  {}", hdr.console_name);
                    println!("Title:    {}", hdr.overseas_title);
                    println!("Region:   {:?}", hdr.region);
                    println!("Size:     {} bytes", hdr.size_bytes);
                    println!("CRC32:    0x{:08X}", hdr.crc32);
                    println!(
                        "Checksum: header=0x{:04X} computed=0x{:04X}",
                        hdr.header_checksum, hdr.computed_checksum
                    );
                }
                Err(err) => {
                    eprintln!("Error loading ROM: {err}");
                    process::exit(1);
                }
            }
        }
        "--headless" => {
            if args.len() < 4 {
                eprintln!("Missing <rom_path> for --headless");
                process::exit(2);
            }
            let frames: u64 = args[2].parse().unwrap_or_else(|_| {
                eprintln!("Invalid frame count: {}", args[2]);
                process::exit(2);
            });
            let rom = read_rom(&args[3]);
            let mut emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
            if let Err(err) = emu.load_rom(&rom) {
                eprintln!("Error loading ROM: {err}");
                process::exit(1);
            }
            let mut audio_buf = vec![0i16; 4096];
            let mut total_samples = 0usize;
            let mut last_geom = None;
            for _ in 0..frames {
                last_geom = Some(emu.step_frame());
                total_samples += emu.drain_audio_i16(&mut audio_buf);
            }
            if let Some(geom) = last_geom {
                println!(
                    "Frames: {} ({}x{}) | FB CRC32: 0x{:08X} | Audio i16 drained: {}",
                    geom.frame_index,
                    geom.width,
                    geom.height,
                    emu.framebuffer_crc32(),
                    total_samples
                );
            }
        }
        other => {
            eprintln!("Unknown command: {other}");
            process::exit(2);
        }
    }
}

fn read_rom(path: &str) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|err| {
        eprintln!("Failed to read {path}: {err}");
        process::exit(1);
    })
}
