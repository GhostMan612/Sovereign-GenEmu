//! Interactive Desktop SDL2 frontend for Sovereign GenEmu (`WO-006`, `Blueprint 07`).

use genemu_core::input::{buttons, PadType};
use genemu_core::rom::build_cleanroom_homebrew_rom;
use genemu_core::{
    save_sram_atomic, GenEmu, DEFAULT_ACTIVE_HEIGHT, DEFAULT_ACTIVE_WIDTH, DEFAULT_SAMPLE_RATE_HZ,
};
use sdl2::audio::{AudioQueue, AudioSpecDesired};
use sdl2::controller::{Axis, Button, GameController};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Scancode;
use sdl2::pixels::PixelFormatEnum;
use sdl2::rect::Rect;
use sdl2::render::TextureAccess;
use std::collections::HashMap;
use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process;
use std::thread;
use std::time::{Duration, Instant};

const DEFAULT_SCALE: u32 = 3;

#[derive(Debug, Clone)]
struct CliConfig {
    rom_path: Option<PathBuf>,
    use_demo: bool,
    scale: u32,
    max_frames: Option<u64>,
    three_button: bool,
}

fn parse_args(args: &[String]) -> Result<CliConfig, String> {
    let mut cfg = CliConfig {
        rom_path: None,
        use_demo: false,
        scale: DEFAULT_SCALE,
        max_frames: None,
        three_button: false,
    };

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--demo" => cfg.use_demo = true,
            "--3button" => cfg.three_button = true,
            "--scale" => {
                i += 1;
                let s = args
                    .get(i)
                    .ok_or_else(|| "Missing integer after --scale".to_string())?;
                cfg.scale = s
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid scale: {s}"))?
                    .clamp(1, 8);
            }
            "--frames" => {
                i += 1;
                let f = args
                    .get(i)
                    .ok_or_else(|| "Missing count after --frames".to_string())?;
                cfg.max_frames = Some(
                    f.parse::<u64>()
                        .map_err(|_| format!("Invalid frame count: {f}"))?,
                );
            }
            "--help" | "-h" => {
                return Err(
                    "Usage: genemu-desktop (<rom_path> | --demo) [--scale N] [--frames N] [--3button]"
                        .to_string(),
                );
            }
            arg if arg.starts_with('-') => {
                return Err(format!("Unknown option: {arg}"));
            }
            path => {
                cfg.rom_path = Some(PathBuf::from(path));
            }
        }
        i += 1;
    }

    if !cfg.use_demo && cfg.rom_path.is_none() {
        return Err(
            "Usage: genemu-desktop (<rom_path> | --demo) [--scale N] [--frames N] [--3button]"
                .to_string(),
        );
    }
    Ok(cfg)
}

/// Computes a centered 4:3 letterboxed/pillarboxed `(x, y, w, h)` viewport inside `(win_w, win_h)`.
pub fn compute_4_3_viewport(win_w: u32, win_h: u32) -> (i32, i32, u32, u32) {
    let safe_w = win_w.max(4);
    let safe_h = win_h.max(3);
    if u64::from(safe_w) * 3 >= u64::from(safe_h) * 4 {
        let target_w = ((u64::from(safe_h) * 4) / 3).max(1) as u32;
        let x = ((safe_w.saturating_sub(target_w)) / 2) as i32;
        (x, 0, target_w, safe_h)
    } else {
        let target_h = ((u64::from(safe_w) * 3) / 4).max(1) as u32;
        let y = ((safe_h.saturating_sub(target_h)) / 2) as i32;
        (0, y, safe_w, target_h)
    }
}

fn write_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp_atomic");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

fn savestate_path_for(rom_path: Option<&Path>) -> PathBuf {
    match rom_path {
        Some(p) => p.with_extension("sgen"),
        None => env::temp_dir().join("sovereign_genemu_demo.sgen"),
    }
}

fn read_keyboard_pad(kb: &sdl2::keyboard::KeyboardState<'_>) -> u16 {
    let mut mask = 0u16;
    if kb.is_scancode_pressed(Scancode::Up) || kb.is_scancode_pressed(Scancode::W) {
        mask |= buttons::UP;
    }
    if kb.is_scancode_pressed(Scancode::Down) {
        mask |= buttons::DOWN;
    }
    if kb.is_scancode_pressed(Scancode::Left) {
        mask |= buttons::LEFT;
    }
    if kb.is_scancode_pressed(Scancode::Right) {
        mask |= buttons::RIGHT;
    }
    if kb.is_scancode_pressed(Scancode::Z) {
        mask |= buttons::A;
    }
    if kb.is_scancode_pressed(Scancode::X) {
        mask |= buttons::B;
    }
    if kb.is_scancode_pressed(Scancode::C) {
        mask |= buttons::C;
    }
    if kb.is_scancode_pressed(Scancode::A) {
        mask |= buttons::X;
    }
    if kb.is_scancode_pressed(Scancode::S) {
        mask |= buttons::Y;
    }
    if kb.is_scancode_pressed(Scancode::D) {
        mask |= buttons::Z;
    }
    if kb.is_scancode_pressed(Scancode::Return) {
        mask |= buttons::START;
    }
    if kb.is_scancode_pressed(Scancode::RShift) || kb.is_scancode_pressed(Scancode::Tab) {
        mask |= buttons::MODE;
    }
    mask
}

fn read_controller_pad(ctrl: &GameController) -> u16 {
    const DEADZONE: i16 = 12_000;
    let mut mask = 0u16;
    if ctrl.button(Button::DPadUp) || ctrl.axis(Axis::LeftY) < -DEADZONE {
        mask |= buttons::UP;
    }
    if ctrl.button(Button::DPadDown) || ctrl.axis(Axis::LeftY) > DEADZONE {
        mask |= buttons::DOWN;
    }
    if ctrl.button(Button::DPadLeft) || ctrl.axis(Axis::LeftX) < -DEADZONE {
        mask |= buttons::LEFT;
    }
    if ctrl.button(Button::DPadRight) || ctrl.axis(Axis::LeftX) > DEADZONE {
        mask |= buttons::RIGHT;
    }
    if ctrl.button(Button::X) {
        mask |= buttons::A;
    }
    if ctrl.button(Button::A) {
        mask |= buttons::B;
    }
    if ctrl.button(Button::B) {
        mask |= buttons::C;
    }
    if ctrl.button(Button::LeftShoulder) {
        mask |= buttons::X;
    }
    if ctrl.button(Button::Y) {
        mask |= buttons::Y;
    }
    if ctrl.button(Button::RightShoulder) {
        mask |= buttons::Z;
    }
    if ctrl.button(Button::Start) {
        mask |= buttons::START;
    }
    if ctrl.button(Button::Back) {
        mask |= buttons::MODE;
    }
    mask
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let cfg = match parse_args(&args) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("{msg}");
            process::exit(2);
        }
    };

    let rom_bytes = if cfg.use_demo {
        build_cleanroom_homebrew_rom()
    } else {
        let p = cfg.rom_path.as_ref().expect("rom_path checked");
        fs::read(p).unwrap_or_else(|err| {
            eprintln!("Failed to read ROM {}: {err}", p.display());
            process::exit(1);
        })
    };

    let mut emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
    let hdr = emu.load_rom(&rom_bytes).unwrap_or_else(|err| {
        eprintln!("Invalid Genesis ROM: {err}");
        process::exit(1);
    });
    if cfg.three_button {
        emu.set_pad_type(0, PadType::ThreeButton);
        emu.set_pad_type(1, PadType::ThreeButton);
    }

    let sram_path = cfg.rom_path.as_ref().map(|p| p.with_extension("srm"));
    if let Some(ref sp) = sram_path {
        if let Ok(bytes) = fs::read(sp) {
            emu.load_sram(&bytes);
        }
    }

    let sdl = sdl2::init().unwrap_or_else(|err| {
        eprintln!("SDL2 init error: {err}");
        process::exit(1);
    });
    let video = sdl.video().unwrap_or_else(|err| {
        eprintln!("SDL2 video init error: {err}");
        process::exit(1);
    });
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "0");

    let win_w = (DEFAULT_ACTIVE_WIDTH as u32) * cfg.scale;
    let win_h = (DEFAULT_ACTIVE_HEIGHT as u32) * cfg.scale;
    let title = format!("Sovereign GenEmu — {}", hdr.overseas_title);
    let window = video
        .window(&title, win_w, win_h)
        .position_centered()
        .resizable()
        .build()
        .unwrap_or_else(|err| {
            eprintln!("Window creation failed: {err}");
            process::exit(1);
        });

    let mut canvas = window.into_canvas().build().unwrap_or_else(|err| {
        eprintln!("Renderer creation failed: {err}");
        process::exit(1);
    });

    let texture_creator = canvas.texture_creator();
    let mut tex_w = DEFAULT_ACTIVE_WIDTH as u32;
    let mut tex_h = DEFAULT_ACTIVE_HEIGHT as u32;
    let mut texture = texture_creator
        .create_texture(
            PixelFormatEnum::ABGR8888,
            TextureAccess::Streaming,
            tex_w,
            tex_h,
        )
        .unwrap_or_else(|err| {
            eprintln!("Texture creation failed: {err}");
            process::exit(1);
        });

    let audio_queue: Option<AudioQueue<i16>> = sdl.audio().ok().and_then(|audio| {
        let spec = AudioSpecDesired {
            freq: Some(DEFAULT_SAMPLE_RATE_HZ as i32),
            channels: Some(2),
            samples: Some(1024),
        };
        let queue = audio.open_queue::<i16, _>(None, &spec).ok()?;
        queue.resume();
        Some(queue)
    });

    let controller_sys = sdl.game_controller().ok();
    let mut controllers: HashMap<u32, GameController> = HashMap::new();
    if let Some(ref csys) = controller_sys {
        if let Ok(num) = csys.num_joysticks() {
            for idx in 0..num {
                if csys.is_game_controller(idx) {
                    if let Ok(c) = csys.open(idx) {
                        controllers.insert(c.instance_id(), c);
                    }
                }
            }
        }
    }

    let mut events = sdl.event_pump().unwrap_or_else(|err| {
        eprintln!("Event pump failed: {err}");
        process::exit(1);
    });

    let state_path = savestate_path_for(cfg.rom_path.as_deref());
    let frame_duration = Duration::from_secs_f64(1.0 / hdr.region.fps());
    let mut audio_buf = vec![0i16; 4096];
    let mut cur_win_w = win_w;
    let mut cur_win_h = win_h;
    let mut frames_executed = 0u64;

    'running: loop {
        let frame_start = Instant::now();

        for event in events.poll_iter() {
            match event {
                Event::Quit { .. }
                | Event::KeyDown {
                    scancode: Some(Scancode::Escape),
                    ..
                } => break 'running,
                Event::KeyDown {
                    scancode: Some(Scancode::R),
                    repeat: false,
                    ..
                } => {
                    emu.reset(false);
                }
                Event::KeyDown {
                    scancode: Some(Scancode::F5),
                    repeat: false,
                    ..
                } => {
                    if let Ok(bytes) = emu.save_state() {
                        if let Err(err) = write_file_atomic(&state_path, &bytes) {
                            eprintln!("Save state write failed: {err}");
                        }
                    }
                }
                Event::KeyDown {
                    scancode: Some(Scancode::F8),
                    repeat: false,
                    ..
                } => {
                    if let Ok(bytes) = fs::read(&state_path) {
                        if let Err(err) = emu.load_state(&bytes) {
                            eprintln!("Save state rejected: {err}");
                        }
                    }
                }
                Event::Window {
                    win_event: WindowEvent::Resized(w, h) | WindowEvent::SizeChanged(w, h),
                    ..
                } => {
                    cur_win_w = w.max(1) as u32;
                    cur_win_h = h.max(1) as u32;
                }
                Event::ControllerDeviceAdded { which, .. } => {
                    if let Some(ref csys) = controller_sys {
                        if csys.is_game_controller(which) {
                            if let Ok(c) = csys.open(which) {
                                controllers.insert(c.instance_id(), c);
                            }
                        }
                    }
                }
                Event::ControllerDeviceRemoved { which, .. } => {
                    controllers.remove(&which);
                }
                _ => {}
            }
        }

        let mut p1 = read_keyboard_pad(&events.keyboard_state());
        let mut p2 = 0u16;
        let mut pad_iter = controllers.values();
        if let Some(c1) = pad_iter.next() {
            p1 |= read_controller_pad(c1);
        }
        if let Some(c2) = pad_iter.next() {
            p2 |= read_controller_pad(c2);
        }
        emu.set_input(0, p1);
        emu.set_input(1, p2);

        let geom = emu.step_frame();
        if geom.width as u32 != tex_w || geom.height as u32 != tex_h {
            tex_w = geom.width as u32;
            tex_h = geom.height as u32;
            if let Ok(new_tex) = texture_creator.create_texture(
                PixelFormatEnum::ABGR8888,
                TextureAccess::Streaming,
                tex_w,
                tex_h,
            ) {
                texture = new_tex;
            }
        }

        let _ = texture.update(None, emu.framebuffer_rgba(), geom.width * 4);
        let (vx, vy, vw, vh) = compute_4_3_viewport(cur_win_w, cur_win_h);
        canvas.set_draw_color(sdl2::pixels::Color::RGB(0, 0, 0));
        canvas.clear();
        let _ = canvas.copy(&texture, None, Some(Rect::new(vx, vy, vw, vh)));
        canvas.present();

        let drained = emu.drain_audio_i16(&mut audio_buf);
        if let Some(ref queue) = audio_queue {
            let max_queued_bytes = DEFAULT_SAMPLE_RATE_HZ * 4 / 6;
            if queue.size() < max_queued_bytes {
                let _ = queue.queue_audio(&audio_buf[..drained]);
            }
        }

        frames_executed += 1;
        if let Some(limit) = cfg.max_frames {
            if frames_executed >= limit {
                break 'running;
            }
        }

        let elapsed = frame_start.elapsed();
        if elapsed < frame_duration {
            thread::sleep(frame_duration - elapsed);
        }
    }

    if let Some(ref sp) = sram_path {
        if let Some(dirty) = emu.take_sram_if_dirty() {
            if let Err(err) = save_sram_atomic(sp, &dirty) {
                eprintln!("Atomic SRAM flush failed: {err}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_preserves_4_3_aspect_with_pillarbox_and_letterbox() {
        assert_eq!(compute_4_3_viewport(960, 720), (0, 0, 960, 720));
        assert_eq!(compute_4_3_viewport(1280, 720), (160, 0, 960, 720));
        assert_eq!(compute_4_3_viewport(800, 1000), (0, 200, 800, 600));
        let (_, _, w, h) = compute_4_3_viewport(0, 0);
        assert!(w >= 1 && h >= 1);
    }

    #[test]
    fn cli_arg_parser_handles_demo_scale_frames_and_errors() {
        let cfg = parse_args(&[
            "genemu-desktop".into(),
            "--demo".into(),
            "--scale".into(),
            "4".into(),
            "--frames".into(),
            "10".into(),
            "--3button".into(),
        ])
        .expect("valid demo args");
        assert!(cfg.use_demo);
        assert_eq!(cfg.scale, 4);
        assert_eq!(cfg.max_frames, Some(10));
        assert!(cfg.three_button);

        assert!(parse_args(&["genemu-desktop".into()]).is_err());
        assert!(parse_args(&["genemu-desktop".into(), "--bogus".into()]).is_err());
    }
}
