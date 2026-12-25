//! Sega Genesis 3-button and 6-button TH-toggle controller state machines (`Blueprint 05`).

use crate::GenEmuError;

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

pub const SIX_BUTTON_TIMEOUT_SCANLINES: u8 = 25;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PadType {
    ThreeButton = 0,
    SixButton = 1,
}

impl PadType {
    pub fn from_byte(val: u8) -> Result<Self, GenEmuError> {
        match val {
            0 => Ok(PadType::ThreeButton),
            1 => Ok(PadType::SixButton),
            _ => Err(GenEmuError::InvalidSaveState("invalid controller pad type")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControllerPort {
    pub pad_type: PadType,
    pub data_latch: u8,
    pub ctrl: u8,
    pub buttons: u16,
    pub step: u8,
    pub timeout_lines: u8,
}

impl Default for ControllerPort {
    fn default() -> Self {
        Self::new(PadType::SixButton)
    }
}

impl ControllerPort {
    pub fn new(pad_type: PadType) -> Self {
        Self {
            pad_type,
            data_latch: 0x40,
            ctrl: 0x00,
            buttons: 0,
            step: 0,
            timeout_lines: 0,
        }
    }

    pub fn reset(&mut self) {
        self.data_latch = 0x40;
        self.ctrl = 0x00;
        self.step = 0;
        self.timeout_lines = 0;
    }

    pub fn set_buttons(&mut self, bits: u16) {
        self.buttons = bits & buttons::VALID_MASK;
    }

    #[inline]
    fn effective_th(&self) -> bool {
        if (self.ctrl & 0x40) != 0 {
            (self.data_latch & 0x40) != 0
        } else {
            true
        }
    }

    fn on_th_transition(&mut self, old_th: bool, new_th: bool) {
        if old_th != new_th && self.pad_type == PadType::SixButton {
            self.step = (self.step + 1) & 7;
            self.timeout_lines = SIX_BUTTON_TIMEOUT_SCANLINES;
        }
    }

    pub fn write_data(&mut self, val: u8) {
        let old_th = self.effective_th();
        self.data_latch = val;
        let new_th = self.effective_th();
        self.on_th_transition(old_th, new_th);
    }

    pub fn write_ctrl(&mut self, val: u8) {
        let old_th = self.effective_th();
        self.ctrl = val;
        let new_th = self.effective_th();
        self.on_th_transition(old_th, new_th);
    }

    #[inline]
    fn pin_low(&self, mask: u16) -> u8 {
        if (self.buttons & mask) != 0 {
            0
        } else {
            1
        }
    }

    /// Reads active-low controller port DATA register respecting `CTRL` direction bits.
    pub fn read_data(&self) -> u8 {
        let th = self.effective_th();
        let up = self.pin_low(buttons::UP);
        let down = self.pin_low(buttons::DOWN);
        let left = self.pin_low(buttons::LEFT);
        let right = self.pin_low(buttons::RIGHT);
        let a = self.pin_low(buttons::A);
        let b = self.pin_low(buttons::B);
        let c = self.pin_low(buttons::C);
        let start = self.pin_low(buttons::START);
        let x = self.pin_low(buttons::X);
        let y = self.pin_low(buttons::Y);
        let z = self.pin_low(buttons::Z);
        let mode = self.pin_low(buttons::MODE);

        let std_pins = |is_th_high: bool| -> u8 {
            if is_th_high {
                0x40 | (c << 5) | (b << 4) | (right << 3) | (left << 2) | (down << 1) | up
            } else {
                (start << 5) | (a << 4) | (down << 1) | up
            }
        };

        let input_pins = match self.pad_type {
            PadType::ThreeButton => std_pins(th),
            PadType::SixButton => match self.step {
                0..=4 => std_pins(th),
                5 => (start << 5) | (a << 4),
                6 => 0x40 | (c << 5) | (b << 4) | (mode << 3) | (x << 2) | (y << 1) | z,
                _ => (start << 5) | (a << 4) | 0x0F,
            },
        };

        (self.data_latch & self.ctrl) | (input_pins & !self.ctrl)
    }

    /// Called once per scanline; resets 6-button step counter after 25 idle scanlines.
    pub fn tick_scanline(&mut self) {
        if self.timeout_lines > 0 {
            self.timeout_lines -= 1;
            if self.timeout_lines == 0 {
                self.step = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_button_pad_active_low_truth_table_and_ctrl_mask() {
        let mut port = ControllerPort::new(PadType::ThreeButton);
        port.write_ctrl(0x40);
        port.set_buttons(buttons::UP | buttons::C | buttons::START | buttons::A);

        port.write_data(0x40);
        assert_eq!(port.read_data(), 0x5E);

        port.write_data(0x00);
        assert_eq!(port.read_data(), 0x02);

        port.write_ctrl(0x41);
        port.write_data(0x41);
        assert_eq!(port.read_data() & 1, 1);
    }

    #[test]
    fn six_button_pad_full_8_step_th_sequence_and_25_line_timeout() {
        let mut port = ControllerPort::new(PadType::SixButton);
        port.write_ctrl(0x40);
        port.write_data(0x40);
        assert_eq!(port.step, 0);

        port.set_buttons(buttons::X | buttons::Z);

        port.write_data(0x00);
        assert_eq!(port.step, 1);
        assert_eq!(port.read_data() & 0x0F, 0x03);

        port.write_data(0x40);
        assert_eq!(port.step, 2);
        assert_eq!(port.read_data() & 0x0F, 0x0F);

        port.write_data(0x00);
        assert_eq!(port.step, 3);

        port.write_data(0x40);
        assert_eq!(port.step, 4);

        port.write_data(0x00);
        assert_eq!(port.step, 5);
        assert_eq!(port.read_data() & 0x0F, 0x00);

        port.write_data(0x40);
        assert_eq!(port.step, 6);
        assert_eq!(port.read_data() & 0x0F, 0x0A);

        port.write_data(0x00);
        assert_eq!(port.step, 7);
        assert_eq!(port.read_data() & 0x0F, 0x0F);

        port.write_data(0x40);
        assert_eq!(port.step, 0);
        port.write_data(0x00);
        assert_eq!(port.step, 1);
        for _ in 0..24 {
            port.tick_scanline();
            assert_eq!(port.step, 1);
        }
        port.tick_scanline();
        assert_eq!(port.step, 0);
    }
}
