//! Stereo YM2612 + PSG mixer, 1-pole DC blocker (`R = 0.995`), and exact-ratio resampler (`ADR-0004`).

use crate::clock::{NTSC_MCLK_HZ, YM2612_DIVIDER};
use std::collections::VecDeque;

const DC_BLOCK_R: f32 = 0.995;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioResampler {
    pub sample_rate: u32,
    pub mclk_hz: u64,
    pub phase_num: u64,
    pub dc_prev_in_l: f32,
    pub dc_prev_out_l: f32,
    pub dc_prev_in_r: f32,
    pub dc_prev_out_r: f32,
    pub last_l: f32,
    pub last_r: f32,
}

impl AudioResampler {
    pub fn new(sample_rate: u32, mclk_hz: u64) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000),
            mclk_hz: if mclk_hz == 0 { NTSC_MCLK_HZ } else { mclk_hz },
            phase_num: 0,
            dc_prev_in_l: 0.0,
            dc_prev_out_l: 0.0,
            dc_prev_in_r: 0.0,
            dc_prev_out_r: 0.0,
            last_l: 0.0,
            last_r: 0.0,
        }
    }

    pub fn reset(&mut self, mclk_hz: u64) {
        self.mclk_hz = if mclk_hz == 0 { NTSC_MCLK_HZ } else { mclk_hz };
        self.phase_num = 0;
        self.dc_prev_in_l = 0.0;
        self.dc_prev_out_l = 0.0;
        self.dc_prev_in_r = 0.0;
        self.dc_prev_out_r = 0.0;
        self.last_l = 0.0;
        self.last_r = 0.0;
    }

    /// Consumes one native FM-rate sample (`MCLK / 1008`), mixes PSG mono, applies 1-pole DC blocker,
    /// and emits resampled interleaved stereo `i16` samples into `ring`.
    pub fn push_native_sample(
        &mut self,
        fm_l: i32,
        fm_r: i32,
        psg_mono: i32,
        ring: &mut VecDeque<i16>,
    ) {
        let psg_mix = psg_mono >> 1;
        let in_l = (fm_l + psg_mix) as f32;
        let in_r = (fm_r + psg_mix) as f32;

        // 1-pole high-pass DC-blocking filter: y[n] = x[n] - x[n-1] + 0.995 * y[n-1]
        let filt_l = in_l - self.dc_prev_in_l + DC_BLOCK_R * self.dc_prev_out_l;
        self.dc_prev_in_l = in_l;
        self.dc_prev_out_l = filt_l;

        let filt_r = in_r - self.dc_prev_in_r + DC_BLOCK_R * self.dc_prev_out_r;
        self.dc_prev_in_r = in_r;
        self.dc_prev_out_r = filt_r;

        let step = u64::from(self.sample_rate) * u64::from(YM2612_DIVIDER);
        self.phase_num += step;
        while self.phase_num >= self.mclk_hz {
            self.phase_num -= self.mclk_hz;
            let frac = 1.0 - (self.phase_num as f32 / step as f32);
            let interp_l = self.last_l + (filt_l - self.last_l) * frac;
            let interp_r = self.last_r + (filt_r - self.last_r) * frac;

            let clamped_l = interp_l
                .round()
                .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
            let clamped_r = interp_r
                .round()
                .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
            ring.push_back(clamped_l);
            ring.push_back(clamped_r);
        }

        self.last_l = filt_l;
        self.last_r = filt_r;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dc_blocker_attenuates_constant_dac_offset_and_clamps_bounds() {
        let mut resampler = AudioResampler::new(44_100, NTSC_MCLK_HZ);
        let mut ring = VecDeque::new();

        // Feed 2,000 samples of constant DC offset (+10,000)
        for _ in 0..2_000 {
            resampler.push_native_sample(10_000, -10_000, 0, &mut ring);
        }
        assert!(ring.len() > 2_000);
        // Final samples must have decayed close to zero (< 50)
        let last_r = ring.pop_back().unwrap();
        let last_l = ring.pop_back().unwrap();
        assert!(
            last_l.abs() < 50,
            "DC blocker failed to attenuate L: {last_l}"
        );
        assert!(
            last_r.abs() < 50,
            "DC blocker failed to attenuate R: {last_r}"
        );

        // Huge transient clamps cleanly into i16 bounds without overflow/wrap
        ring.clear();
        resampler.push_native_sample(100_000, -100_000, 0, &mut ring);
        resampler.push_native_sample(100_000, -100_000, 0, &mut ring);
        assert!(ring.iter().any(|&s| s == i16::MAX));
        assert!(ring.iter().any(|&s| s == i16::MIN));
    }
}
