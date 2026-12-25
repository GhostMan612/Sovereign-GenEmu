//! Headless verification & `SGMV` replay runner for Sovereign GenEmu (`WO-001`, `WO-009`).

use genemu_core::replay::SgmvReplay;
use genemu_core::rom::crc32_ieee;
use genemu_core::{GenEmu, DEFAULT_SAMPLE_RATE_HZ};
use std::env;
use std::fs;
use std::process;

fn main() {
    let args: Vec<String> = env::args().collect();
    match run_cli(&args) {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
        }
        Err((code, msg)) => {
            eprintln!("{msg}");
            process::exit(code);
        }
    }
}

pub fn run_cli(args: &[String]) -> Result<String, (i32, String)> {
    if args.len() < 3 {
        return Err((
            2,
            "Usage:\n  genemu-cli --info <rom_path>\n  genemu-cli --headless <frames> <rom_path>\n  genemu-cli --replay <file.sgmv> <rom_path>\n  genemu-cli --record <out.sgmv> <frames> <rom_path>"
                .to_string(),
        ));
    }

    match args[1].as_str() {
        "--info" => {
            let rom = read_rom(&args[2])?;
            let mut emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
            match emu.load_rom(&rom) {
                Ok(hdr) => Ok(format!(
                    "Console:  {}\nTitle:    {}\nRegion:   {:?}\nSize:     {} bytes\nCRC32:    0x{:08X}\nChecksum: header=0x{:04X} computed=0x{:04X}",
                    hdr.console_name,
                    hdr.overseas_title,
                    hdr.region,
                    hdr.size_bytes,
                    hdr.crc32,
                    hdr.header_checksum,
                    hdr.computed_checksum
                )),
                Err(err) => Err((1, format!("Error loading ROM: {err}"))),
            }
        }
        "--headless" => {
            if args.len() < 4 {
                return Err((2, "Missing <rom_path> for --headless".to_string()));
            }
            let frames: u64 = args[2]
                .parse()
                .map_err(|_| (2, format!("Invalid frame count: {}", args[2])))?;
            let rom = read_rom(&args[3])?;
            let mut emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
            if let Err(err) = emu.load_rom(&rom) {
                return Err((1, format!("Error loading ROM: {err}")));
            }
            let mut audio_buf = vec![0i16; 4096];
            let mut total_samples = 0usize;
            let mut last_geom = None;
            for _ in 0..frames {
                last_geom = Some(emu.step_frame());
                total_samples += emu.drain_audio_i16(&mut audio_buf);
            }
            if let Some(geom) = last_geom {
                Ok(format!(
                    "Frames: {} ({}x{}) | FB CRC32: 0x{:08X} | Audio i16 drained: {}",
                    geom.frame_index,
                    geom.width,
                    geom.height,
                    emu.framebuffer_crc32(),
                    total_samples
                ))
            } else {
                Ok("Frames: 0".to_string())
            }
        }
        "--replay" => {
            if args.len() < 4 {
                return Err((2, "Missing <rom_path> for --replay".to_string()));
            }
            let sgmv_bytes = fs::read(&args[2])
                .map_err(|err| (1, format!("Failed to read replay {}: {err}", args[2])))?;
            let rom = read_rom(&args[3])?;
            let mut emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
            let hdr = emu
                .load_rom(&rom)
                .map_err(|err| (1, format!("Error loading ROM: {err}")))?;
            let replay = SgmvReplay::decode(&sgmv_bytes, hdr.crc32)
                .map_err(|err| (1, format!("Invalid SGMV replay: {err}")))?;

            let mut audio_buf = vec![0i16; 4096];
            let mut audio_bytes = Vec::new();
            let mut total_samples = 0usize;
            let mut last_geom = None;
            for &(p1, p2) in &replay.frames {
                emu.set_input(0, p1);
                emu.set_input(1, p2);
                last_geom = Some(emu.step_frame());
                let n = emu.drain_audio_i16(&mut audio_buf);
                total_samples += n;
                for &s in &audio_buf[..n] {
                    audio_bytes.extend_from_slice(&s.to_le_bytes());
                }
            }
            let audio_crc = crc32_ieee(&audio_bytes);
            if let Some(geom) = last_geom {
                Ok(format!(
                    "Replay Frames: {} ({}x{}) | FB CRC32: 0x{:08X} | Audio CRC32: 0x{:08X} | Audio i16 drained: {}",
                    geom.frame_index,
                    geom.width,
                    geom.height,
                    emu.framebuffer_crc32(),
                    audio_crc,
                    total_samples
                ))
            } else {
                Ok("Replay Frames: 0".to_string())
            }
        }
        "--record" => {
            if args.len() < 5 {
                return Err((
                    2,
                    "Usage: genemu-cli --record <out.sgmv> <frames> <rom_path>".to_string(),
                ));
            }
            let out_path = &args[2];
            let frames: usize = args[3]
                .parse()
                .map_err(|_| (2, format!("Invalid frame count: {}", args[3])))?;
            let rom = read_rom(&args[4])?;
            let mut emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
            let hdr = emu
                .load_rom(&rom)
                .map_err(|err| (1, format!("Error loading ROM: {err}")))?;
            let input_frames: Vec<(u16, u16)> =
                (0..frames).map(|i| (((i as u16) & 0x00FF), 0u16)).collect();
            let replay = SgmvReplay::new(hdr.crc32, hdr.region, input_frames);
            fs::write(out_path, replay.encode())
                .map_err(|err| (1, format!("Failed to write replay {out_path}: {err}")))?;
            Ok(format!("Recorded {} frames to {out_path}", frames))
        }
        other => Err((2, format!("Unknown command: {other}"))),
    }
}

fn read_rom(path: &str) -> Result<Vec<u8>, (i32, String)> {
    if path == "--demo" {
        return Ok(genemu_core::rom::build_cleanroom_homebrew_rom());
    }
    fs::read(path).map_err(|err| (1, format!("Failed to read {path}: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use genemu_core::rom::build_cleanroom_homebrew_rom;

    fn write_temp_rom(tag: &str) -> std::path::PathBuf {
        let rom = build_cleanroom_homebrew_rom();
        let path =
            env::temp_dir().join(format!("sovereign_genemu_cli_{tag}_{}.rom", process::id()));
        fs::write(&path, &rom).expect("write temp rom");
        path
    }

    #[test]
    fn cli_info_and_headless_120_golden_crc_succeed() {
        let path = write_temp_rom("info_headless");
        let path_str = path.to_string_lossy().into_owned();

        let info_out = run_cli(&["genemu-cli".into(), "--info".into(), path_str.clone()])
            .expect("info command succeeds");
        assert!(info_out.contains("SEGA MEGA DRIVE"));
        assert!(info_out.contains("SOVEREIGN CLEAN-ROOM VDP TEST"));

        let run1 = run_cli(&[
            "genemu-cli".into(),
            "--headless".into(),
            "120".into(),
            path_str.clone(),
        ])
        .expect("headless 120 succeeds");
        let run2 = run_cli(&[
            "genemu-cli".into(),
            "--headless".into(),
            "120".into(),
            path_str,
        ])
        .expect("headless 120 rerun succeeds");
        assert_eq!(run1, run2);
        assert!(run1.contains("Frames: 120 (320x224)"));
        assert!(run1.contains("FB CRC32: 0x"));
        assert!(!run1.contains("FB CRC32: 0x00000000"));

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn cli_record_and_replay_reproduce_identical_video_and_audio_crc32() {
        let rom_path = write_temp_rom("replay");
        let rom_str = rom_path.to_string_lossy().into_owned();
        let sgmv_path = env::temp_dir().join(format!(
            "sovereign_genemu_cli_replay_{}.sgmv",
            process::id()
        ));
        let sgmv_str = sgmv_path.to_string_lossy().into_owned();

        let rec = run_cli(&[
            "genemu-cli".into(),
            "--record".into(),
            sgmv_str.clone(),
            "30".into(),
            rom_str.clone(),
        ])
        .expect("record sgmv");
        assert!(rec.contains("Recorded 30 frames"));

        let rep1 = run_cli(&[
            "genemu-cli".into(),
            "--replay".into(),
            sgmv_str.clone(),
            rom_str.clone(),
        ])
        .expect("replay run 1");
        let rep2 = run_cli(&["genemu-cli".into(), "--replay".into(), sgmv_str, rom_str])
            .expect("replay run 2");
        assert_eq!(rep1, rep2);
        assert!(rep1.contains("Replay Frames: 30 (320x224)"));
        assert!(rep1.contains("FB CRC32: 0x"));
        assert!(rep1.contains("Audio CRC32: 0x"));

        let _ = fs::remove_file(&rom_path);
        let _ = fs::remove_file(&sgmv_path);
    }

    #[test]
    fn cli_rejects_missing_and_unknown_args() {
        let err_missing = run_cli(&["genemu-cli".into()]).unwrap_err();
        assert_eq!(err_missing.0, 2);

        let err_unknown = run_cli(&[
            "genemu-cli".into(),
            "--bogus".into(),
            "nonexistent.rom".into(),
        ])
        .unwrap_err();
        assert_eq!(err_unknown.0, 2);
    }
}
