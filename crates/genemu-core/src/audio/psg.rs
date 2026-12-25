//! Texas Instruments SN76489 Programmable Sound Generator (`Blueprint 04`, `WO-007`).

/// Measured 16-step 2 dB attenuation volume table (0 = max volume, 15 = silent).
pub const PSG_VOLUME_TABLE: [i32; 16] = [
    8191, 6507, 5168, 4105, 3261, 2590, 2057, 1634, 1298, 1031, 819, 651, 517, 411, 326, 0,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Psg {
    pub tone_reg: [u16; 3],
    pub tone_counter: [u16; 3],
    pub tone_polarity: [bool; 3],
    pub vol: [u8; 4],
    pub noise_ctrl: u8,
    pub noise_counter: u16,
    pub noise_polarity: bool,
    pub lfsr: u16,
    pub latched_chan: u8,
    pub latched_is_vol: bool,
}

impl Default for Psg {
    fn default() -> Self {
        Self::new()
    }
}

impl Psg {
    pub fn new() -> Self {
        Self {
            tone_reg: [0; 3],
            tone_counter: [0; 3],
            tone_polarity: [true; 3],
            vol: [0x0F; 4],
            noise_ctrl: 0,
            noise_counter: 0,
            noise_polarity: true,
            lfsr: 0x8000,
            latched_chan: 0,
            latched_is_vol: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn write(&mut self, byte: u8) {
        if (byte & 0x80) != 0 {
            self.latched_chan = (byte >> 5) & 0x03;
            self.latched_is_vol = (byte & 0x10) != 0;
            let data = byte & 0x0F;
            let ch = usize::from(self.latched_chan);
            if self.latched_is_vol {
                self.vol[ch] = data;
            } else if ch < 3 {
                self.tone_reg[ch] = (self.tone_reg[ch] & 0x03F0) | u16::from(data);
            } else {
                self.noise_ctrl = data & 0x07;
                // Hardware invariant: 16-bit LFSR resets to 0x8000 on every noise control write.
                self.lfsr = 0x8000;
            }
        } else {
            let ch = usize::from(self.latched_chan);
            if self.latched_is_vol {
                self.vol[ch] = byte & 0x0F;
            } else if ch < 3 {
                self.tone_reg[ch] = (self.tone_reg[ch] & 0x000F) | (u16::from(byte & 0x3F) << 4);
            } else {
                self.noise_ctrl = byte & 0x07;
                self.lfsr = 0x8000;
            }
        }
    }

    /// Advances the PSG by 1 tick (`MCLK / 240`, ~223,721.56 Hz NTSC).
    pub fn tick(&mut self) {
        for i in 0..3 {
            if self.tone_counter[i] == 0 {
                self.tone_counter[i] = self.tone_reg[i];
                if self.tone_reg[i] <= 1 {
                    self.tone_polarity[i] = true;
                } else {
                    self.tone_polarity[i] = !self.tone_polarity[i];
                }
            } else {
                self.tone_counter[i] -= 1;
            }
        }

        if self.noise_counter == 0 {
            self.noise_counter = match self.noise_ctrl & 3 {
                0 => 0x10,
                1 => 0x20,
                2 => 0x40,
                _ => self.tone_reg[2],
            };
            self.noise_polarity = !self.noise_polarity;
            if self.noise_polarity {
                let feedback = if (self.noise_ctrl & 0x04) != 0 {
                    // White noise: 16-bit LFSR parity of taps 0 and 3 (`lfsr & 0x0009`)
                    (self.lfsr ^ (self.lfsr >> 3)) & 1
                } else {
                    // Periodic noise: tap 0
                    self.lfsr & 1
                };
                self.lfsr = (self.lfsr >> 1) | (feedback << 15);
            }
        } else {
            self.noise_counter -= 1;
        }
    }

    /// Returns mixed mono sample across all 4 channels in `[-32764, +32764]`.
    pub fn output(&self) -> i32 {
        let mut mix = 0i32;
        for i in 0..3 {
            let amp = PSG_VOLUME_TABLE[usize::from(self.vol[i] & 0x0F)];
            if self.tone_reg[i] <= 1 || self.tone_polarity[i] {
                mix += amp;
            } else {
                mix -= amp;
            }
        }
        let noise_amp = PSG_VOLUME_TABLE[usize::from(self.vol[3] & 0x0F)];
        if (self.lfsr & 1) != 0 {
            mix += noise_amp;
        } else {
            mix -= noise_amp;
        }
        mix
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rom::crc32_ieee;

    #[test]
    fn psg_lfsr_resets_to_0x8000_and_generates_deterministic_tone_and_noise_pcm() {
        let mut psg = Psg::new();
        // Muted on reset -> zero output
        assert_eq!(psg.output(), 0);

        // Ch0 tone period = 0x020 (latch low 0, data high 2), volume = 2
        psg.write(0x80);
        psg.write(0x02);
        psg.write(0x92);
        // White noise mode (ctrl = 0x05 -> /32 white), volume = 4
        psg.write(0xE5);
        assert_eq!(psg.lfsr, 0x8000);
        psg.write(0xF4);

        let mut samples = Vec::with_capacity(512);
        for _ in 0..512 {
            psg.tick();
            samples.push(psg.output() as i16);
        }
        assert_ne!(psg.lfsr, 0x8000);

        // Writing noise control again resets LFSR back to 0x8000
        psg.write(0xE1); // Periodic noise
        assert_eq!(psg.lfsr, 0x8000);

        // Confirm non-zero deterministic PCM checksum
        assert!(samples.iter().any(|&s| s != 0));
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let crc1 = crc32_ieee(&bytes);
        assert_ne!(crc1, 0);

        // Second identical run produces bit-exact CRC32
        let mut psg2 = Psg::new();
        psg2.write(0x80);
        psg2.write(0x02);
        psg2.write(0x92);
        psg2.write(0xE5);
        psg2.write(0xF4);
        let mut bytes2 = Vec::with_capacity(1024);
        for _ in 0..512 {
            psg2.tick();
            bytes2.extend_from_slice(&(psg2.output() as i16).to_le_bytes());
        }
        assert_eq!(crc1, crc32_ieee(&bytes2));
    }

    #[test]
    fn psg_tone_period_0_and_1_hold_positive_polarity_for_pcm_tricks() {
        let mut psg = Psg::new();
        psg.write(0x81); // Ch0 period = 1
        psg.write(0x00);
        psg.write(0x90); // Ch0 max vol (8191)
        for _ in 0..20 {
            psg.tick();
            assert_eq!(psg.output(), 8191);
        }
    }
}
