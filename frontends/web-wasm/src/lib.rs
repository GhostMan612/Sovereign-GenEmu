//! WebAssembly bridge for Sovereign GenEmu (`WO-011`).
//!
//! Exposes zero-copy linear-memory framebuffer (`RGBA8888`) and audio (`i16` stereo) pointers
//! alongside ROM loading, 6-button input, `SGEN` save states, and `.srm` battery RAM persistence.

use genemu_core::input::PadType;
use genemu_core::rom::build_cleanroom_homebrew_rom;
use genemu_core::{GenEmu, DEFAULT_ACTIVE_HEIGHT, DEFAULT_ACTIVE_WIDTH, DEFAULT_SAMPLE_RATE_HZ};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn wasm_memory() -> JsValue {
    wasm_bindgen::memory()
}

#[wasm_bindgen]
pub struct WasmGenEmu {
    inner: GenEmu,
    audio_scratch: Vec<i16>,
    active_width: usize,
    active_height: usize,
}

impl WasmGenEmu {
    fn load_rom_internal(&mut self, bytes: &[u8]) -> Result<String, String> {
        let hdr = self.inner.load_rom(bytes).map_err(|e| e.to_string())?;
        let clean_title: String = hdr
            .overseas_title
            .chars()
            .map(|c| match c {
                '|' | '\r' | '\n' => ' ',
                _ => c,
            })
            .collect();
        Ok(format!(
            "{}|{:?}|0x{:08X}",
            clean_title.trim(),
            hdr.region,
            hdr.crc32
        ))
    }

    fn load_demo_internal(&mut self) -> Result<String, String> {
        let rom = build_cleanroom_homebrew_rom();
        self.load_rom_internal(&rom)
    }

    fn save_state_internal(&self) -> Result<Vec<u8>, String> {
        self.inner.save_state().map_err(|e| e.to_string())
    }
}

#[wasm_bindgen]
impl WasmGenEmu {
    #[wasm_bindgen(constructor)]
    pub fn new(sample_rate: u32) -> Self {
        let rate = if sample_rate == 0 {
            DEFAULT_SAMPLE_RATE_HZ
        } else {
            sample_rate
        };
        Self {
            inner: GenEmu::new(rate),
            audio_scratch: vec![0i16; 4096],
            active_width: DEFAULT_ACTIVE_WIDTH,
            active_height: DEFAULT_ACTIVE_HEIGHT,
        }
    }

    pub fn load_rom(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.load_rom_internal(bytes)
            .map_err(|msg| JsValue::from_str(&msg))
    }

    pub fn load_demo_rom(&mut self) -> Result<String, JsValue> {
        self.load_demo_internal()
            .map_err(|msg| JsValue::from_str(&msg))
    }

    pub fn reset(&mut self, hard: bool) {
        self.inner.reset(hard);
    }

    pub fn set_input(&mut self, port: usize, buttons: u16) {
        self.inner.set_input(port, buttons & 0x0FFF);
    }

    pub fn set_pad_type(&mut self, port: usize, six_button: bool) {
        let pad = if six_button {
            PadType::SixButton
        } else {
            PadType::ThreeButton
        };
        self.inner.set_pad_type(port, pad);
    }

    /// Steps one complete video frame, drains interleaved stereo `i16` samples into the internal
    /// linear-memory scratch buffer, and returns the number of `i16` samples drained.
    pub fn step_frame(&mut self) -> usize {
        let geom = self.inner.step_frame();
        self.active_width = geom.width;
        self.active_height = geom.height;
        self.inner.drain_audio_i16(&mut self.audio_scratch)
    }

    pub fn active_width(&self) -> usize {
        self.active_width
    }

    pub fn active_height(&self) -> usize {
        self.active_height
    }

    pub fn framebuffer_ptr(&self) -> *const u8 {
        self.inner.framebuffer_rgba().as_ptr()
    }

    pub fn framebuffer_len(&self) -> usize {
        self.inner.framebuffer_rgba().len()
    }

    pub fn framebuffer_crc32(&self) -> u32 {
        self.inner.framebuffer_crc32()
    }

    pub fn audio_ptr(&self) -> *const i16 {
        self.audio_scratch.as_ptr()
    }

    pub fn save_state(&self) -> Result<Vec<u8>, JsValue> {
        self.save_state_internal()
            .map_err(|msg| JsValue::from_str(&msg))
    }

    pub fn load_state(&mut self, data: &[u8]) -> bool {
        self.inner.load_state(data).is_ok()
    }

    pub fn load_sram(&mut self, data: &[u8]) {
        self.inner.load_sram(data);
    }

    pub fn take_dirty_sram(&mut self) -> Option<Vec<u8>> {
        self.inner.take_sram_if_dirty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_wrapper_reproduces_golden_120_frame_crc_and_savestate() {
        let mut emu = WasmGenEmu::new(44_100);
        let summary = emu.load_demo_internal().expect("demo rom loads");
        assert!(summary.contains("SOVEREIGN"));

        let mut total_audio = 0usize;
        for _ in 0..60 {
            total_audio += emu.step_frame();
        }
        let snap = emu.save_state_internal().expect("save_state");
        for _ in 0..60 {
            total_audio += emu.step_frame();
        }
        assert_eq!(emu.active_width(), 320);
        assert_eq!(emu.active_height(), 224);
        assert_eq!(emu.framebuffer_len(), 320 * 224 * 4);
        assert_eq!(emu.framebuffer_crc32(), 0x87DB_FE2D);
        assert!(total_audio > 100_000);

        assert!(emu.load_state(&snap));
        for _ in 0..60 {
            let _ = emu.step_frame();
        }
        assert_eq!(emu.framebuffer_crc32(), 0x87DB_FE2D);
    }
}
