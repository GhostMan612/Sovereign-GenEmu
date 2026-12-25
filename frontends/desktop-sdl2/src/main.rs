//! Desktop SDL2 frontend entry skeleton (implemented in WO-006).

use genemu_core::{GenEmu, DEFAULT_SAMPLE_RATE_HZ};

fn main() {
    let _emu = GenEmu::new(DEFAULT_SAMPLE_RATE_HZ);
    println!("Sovereign GenEmu Desktop SDL2 shell ready for WO-006 wiring.");
}
