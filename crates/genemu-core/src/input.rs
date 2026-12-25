//! Sega Genesis 3-button and 6-button controller bitmask definitions.

pub mod buttons {
    pub const UP: u16 = 0x0001;
    pub const DOWN: u16 = 0x0002;
    pub const LEFT: u16 = 0x0004;
    pub const RIGHT: u16 = 0x0008;
    pub const A: u16 = 0x0010;
    pub const B: u16 = 0x0020;
    pub const C: u16 = 0x0040;
    pub const START: u16 = 0x0080;
    pub const X: u16 = 0x0100;
    pub const Y: u16 = 0x0200;
    pub const Z: u16 = 0x0400;
    pub const MODE: u16 = 0x0800;
    pub const VALID_MASK: u16 = 0x0FFF;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PadState {
    bits: u16,
}

impl PadState {
    pub fn set(&mut self, bits: u16) {
        self.bits = bits & buttons::VALID_MASK;
    }

    pub fn bits(self) -> u16 {
        self.bits
    }

    pub fn is_pressed(self, mask: u16) -> bool {
        (self.bits & mask) != 0
    }
}
