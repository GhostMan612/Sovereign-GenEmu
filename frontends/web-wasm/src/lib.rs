//! WebAssembly bridge skeleton (implemented in WO-011).

use genemu_core::{GenEmu, DEFAULT_SAMPLE_RATE_HZ};

pub struct WasmGenEmu {
    inner: GenEmu,
    audio_scratch: Vec<i16>,
}

impl WasmGenEmu {
    pub fn new(sample_rate: u32) -> Self {
        let rate = if sample_rate == 0 {
            DEFAULT_SAMPLE_RATE_HZ
        } else {
            sample_rate
        };
        Self {
            inner: GenEmu::new(rate),
            audio_scratch: vec![0i16; 4096],
        }
    }

    pub fn framebuffer_ptr(&self) -> *const u8 {
        self.inner.framebuffer_rgba().as_ptr()
    }

    pub fn audio_ptr(&self) -> *const i16 {
        self.audio_scratch.as_ptr()
    }
}
