//! Android JNI bridge skeleton (implemented in WO-010).
//! Build with:
//! RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384" cargo ndk -t arm64-v8a build --release

use genemu_core::{GenEmu, DEFAULT_SAMPLE_RATE_HZ};

pub fn create_instance(sample_rate: u32) -> Box<GenEmu> {
    let rate = if sample_rate == 0 {
        DEFAULT_SAMPLE_RATE_HZ
    } else {
        sample_rate
    };
    Box::new(GenEmu::new(rate))
}
