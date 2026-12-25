//! Yamaha YM2612 (OPN2) 6-Channel 4-Operator FM Synthesizer + Ch6 DAC (`Blueprint 04`, `WO-008`).

use std::sync::OnceLock;

/// Register slot offset `(reg >> 2) & 3` maps to hardware operators `[Op1, Op3, Op2, Op4]`.
const SLOT_MAP: [usize; 4] = [0, 2, 1, 3];

/// Hardware detune (`DT1` magnitude 0..3) delta table indexed by `[dt_mag][keycode 0..31]`.
const DT_TABLE: [[u32; 32]; 4] = [
    [0; 32],
    [
        0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 6, 6, 7, 8, 8,
        8, 8,
    ],
    [
        1, 1, 1, 1, 2, 2, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 6, 6, 7, 8, 8, 9, 10, 11, 12, 13, 14,
        16, 16, 16, 16,
    ],
    [
        2, 2, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 6, 6, 7, 8, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19,
        20, 22, 22, 22, 22,
    ],
];

/// LFO clock divider periods in FM sample ticks (indexed by `$22` bits 2..0).
const LFO_PERIODS: [u32; 8] = [108, 77, 71, 67, 62, 44, 8, 5];

/// EG attenuation increment table indexed by `[rate_row][eg_cycle & 7]`.
const EG_INC_TABLE: [[u16; 8]; 19] = [
    [0, 0, 0, 0, 0, 0, 0, 0], // 0: stopped
    [0, 1, 0, 1, 0, 1, 0, 1], // 1
    [0, 1, 0, 1, 1, 1, 0, 1], // 2
    [0, 1, 1, 1, 0, 1, 1, 1], // 3
    [0, 1, 1, 1, 1, 1, 1, 1], // 4
    [1, 1, 1, 1, 1, 1, 1, 1], // 5
    [1, 1, 1, 2, 1, 1, 1, 2], // 6
    [1, 2, 1, 2, 1, 2, 1, 2], // 7
    [1, 2, 2, 2, 1, 2, 2, 2], // 8
    [2, 2, 2, 2, 2, 2, 2, 2], // 9
    [2, 2, 2, 4, 2, 2, 2, 4], // 10
    [2, 4, 2, 4, 2, 4, 2, 4], // 11
    [2, 4, 4, 4, 2, 4, 4, 4], // 12
    [4, 4, 4, 4, 4, 4, 4, 4], // 13
    [4, 4, 4, 8, 4, 4, 4, 8], // 14
    [4, 8, 4, 8, 4, 8, 4, 8], // 15
    [4, 8, 8, 8, 4, 8, 8, 8], // 16
    [8, 8, 8, 8, 8, 8, 8, 8], // 17
    [8, 8, 8, 8, 8, 8, 8, 8], // 18 (max)
];

struct FmTables {
    log_sin: [u16; 256],
    exp2: [u16; 256],
}

static FM_TABLES: OnceLock<FmTables> = OnceLock::new();

fn fm_tables() -> &'static FmTables {
    FM_TABLES.get_or_init(|| {
        let mut log_sin = [0u16; 256];
        for (i, slot) in log_sin.iter_mut().enumerate() {
            let angle = (i as f64 + 0.5) * std::f64::consts::FRAC_PI_2 / 256.0;
            let val = (-angle.sin().log2() * 256.0).round();
            *slot = (val.clamp(0.0, 4095.0)) as u16;
        }
        let mut exp2 = [0u16; 256];
        for (i, slot) in exp2.iter_mut().enumerate() {
            let val = (2.0f64.powf(-(i as f64) / 256.0) * 2048.0).round();
            *slot = (val.clamp(0.0, 2048.0)) as u16;
        }
        FmTables { log_sin, exp2 }
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EgPhase {
    Attack = 0,
    Decay1 = 1,
    Decay2 = 2,
    Release = 3,
}

impl EgPhase {
    pub fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(EgPhase::Attack),
            1 => Some(EgPhase::Decay1),
            2 => Some(EgPhase::Decay2),
            3 => Some(EgPhase::Release),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operator {
    pub dt1: u8,
    pub mul: u8,
    pub tl: u8,
    pub rs: u8,
    pub ar: u8,
    pub am: bool,
    pub d1r: u8,
    pub d2r: u8,
    pub sl: u8,
    pub rr: u8,
    pub ssg_eg: u8,

    pub phase: u32,
    pub eg_phase: EgPhase,
    pub eg_level: u16, // 0..=1023 (10-bit attenuation)
    pub key_on: bool,
    pub ssg_invert: bool,
    pub prev_out: [i32; 2],
}

impl Default for Operator {
    fn default() -> Self {
        Self::new()
    }
}

impl Operator {
    pub fn new() -> Self {
        Self {
            dt1: 0,
            mul: 0,
            tl: 0x7F,
            rs: 0,
            ar: 0,
            am: false,
            d1r: 0,
            d2r: 0,
            sl: 0,
            rr: 0,
            ssg_eg: 0,
            phase: 0,
            eg_phase: EgPhase::Release,
            eg_level: 1023,
            key_on: false,
            ssg_invert: false,
            prev_out: [0, 0],
        }
    }

    pub fn key_change(&mut self, on: bool, keycode: u8) {
        if on && !self.key_on {
            self.key_on = true;
            self.phase = 0;
            self.ssg_invert = false;
            let eff_ar = self.effective_rate(self.ar, keycode);
            if eff_ar >= 62 {
                self.eg_level = 0;
                self.eg_phase = EgPhase::Decay1;
            } else {
                self.eg_phase = EgPhase::Attack;
            }
        } else if !on && self.key_on {
            self.key_on = false;
            if (self.ssg_eg & 0x08) != 0 && self.ssg_invert {
                self.eg_level = 512u16.saturating_sub(self.eg_level).min(1023);
                self.ssg_invert = false;
            }
            self.eg_phase = EgPhase::Release;
        }
    }

    #[inline]
    fn effective_rate(&self, base_rate: u8, keycode: u8) -> u8 {
        if base_rate == 0 {
            return 0;
        }
        let ks = keycode >> (3 - (self.rs & 3));
        ((base_rate as u16) * 2 + u16::from(ks)).min(63) as u8
    }

    #[inline]
    fn sustain_level_10b(&self) -> u16 {
        let sl_val = if self.sl == 15 {
            31
        } else {
            u16::from(self.sl)
        };
        sl_val << 5
    }

    pub fn tick_phase(&mut self, fnum: u16, block: u8, pm_delta: i32) {
        let fnum_mod = (i32::from(fnum) + pm_delta).clamp(0, 2047) as u32;
        let base_freq = (fnum_mod << u32::from(block)) >> 1;
        let keycode = compute_keycode(fnum, block) as usize;
        let dt_mag = (self.dt1 & 3) as usize;
        let dt_delta = DT_TABLE[dt_mag][keycode.min(31)];
        let detuned = if (self.dt1 & 4) != 0 {
            base_freq.wrapping_sub(dt_delta)
        } else {
            base_freq.wrapping_add(dt_delta)
        } & 0x1_FFFF;

        let inc = if self.mul == 0 {
            detuned >> 1
        } else {
            detuned.wrapping_mul(u32::from(self.mul))
        };
        self.phase = self.phase.wrapping_add(inc) & 0xF_FFFF;
    }

    pub fn tick_eg(&mut self, eg_counter: u32, keycode: u8) {
        let rate = match self.eg_phase {
            EgPhase::Attack => self.effective_rate(self.ar, keycode),
            EgPhase::Decay1 => self.effective_rate(self.d1r, keycode),
            EgPhase::Decay2 => self.effective_rate(self.d2r, keycode),
            EgPhase::Release => {
                self.effective_rate(self.rr.saturating_mul(2).saturating_add(1), keycode)
            }
        };
        if rate == 0 {
            return;
        }

        let shift = 11u32.saturating_sub(u32::from(rate >> 2));
        if shift > 0 && (eg_counter & ((1u32 << shift) - 1)) != 0 {
            return;
        }
        let cycle = ((eg_counter >> shift) & 7) as usize;
        let row = if rate < 48 {
            usize::from((rate & 3) + 1)
        } else {
            usize::from((rate - 44).min(18))
        };
        let step = EG_INC_TABLE[row][cycle];

        match self.eg_phase {
            EgPhase::Attack => {
                if self.eg_level == 0 {
                    self.eg_phase = EgPhase::Decay1;
                } else {
                    let dec = ((!(i32::from(self.eg_level))) * i32::from(step)) >> 4;
                    let next = (i32::from(self.eg_level) + dec).max(0) as u16;
                    self.eg_level = next;
                    if self.eg_level == 0 {
                        self.eg_phase = EgPhase::Decay1;
                    }
                }
            }
            EgPhase::Decay1 => {
                let mult = if (self.ssg_eg & 0x08) != 0 { 4 } else { 1 };
                self.eg_level = (self.eg_level.saturating_add(step * mult)).min(1023);
                if self.eg_level >= self.sustain_level_10b() {
                    self.eg_phase = EgPhase::Decay2;
                }
            }
            EgPhase::Decay2 => {
                let mult = if (self.ssg_eg & 0x08) != 0 { 4 } else { 1 };
                self.eg_level = (self.eg_level.saturating_add(step * mult)).min(1023);
            }
            EgPhase::Release => {
                self.eg_level = (self.eg_level.saturating_add(step)).min(1023);
            }
        }

        // SSG-EG envelope looping/alternation/hold when reaching threshold (>= 512)
        if (self.ssg_eg & 0x08) != 0 && self.eg_level >= 512 && self.eg_phase != EgPhase::Release {
            let hold = (self.ssg_eg & 0x01) != 0;
            let alt = (self.ssg_eg & 0x02) != 0;
            if hold {
                if alt {
                    self.ssg_invert = !self.ssg_invert;
                }
                self.eg_level = 512;
            } else {
                if alt {
                    self.ssg_invert = !self.ssg_invert;
                }
                self.phase = 0;
                self.eg_level = 0;
                self.eg_phase = EgPhase::Attack;
            }
        }
    }

    pub fn eval_output(&self, modulation: i32, lfo_am_att: u16) -> i32 {
        let mut att = self.eg_level;
        if (self.ssg_eg & 0x08) != 0 && ((self.ssg_eg & 0x04 != 0) ^ self.ssg_invert) {
            att = 512u16.saturating_sub(att);
        }
        att = att
            .saturating_add(u16::from(self.tl) << 3)
            .saturating_add(if self.am { lfo_am_att } else { 0 });
        if att >= 1023 {
            return 0;
        }

        let tables = fm_tables();
        let phase_10b = ((self.phase >> 10) as i32 + modulation) & 0x3FF;
        let quarter = (phase_10b & 0xFF) as usize;
        let idx = if (phase_10b & 0x100) != 0 {
            255 - quarter
        } else {
            quarter
        };
        let total_log = u32::from(tables.log_sin[idx]) + (u32::from(att) << 2);
        let shift = total_log >> 8;
        if shift >= 13 {
            return 0;
        }
        let mag = i32::from(tables.exp2[(total_log & 0xFF) as usize]) >> shift;
        if (phase_10b & 0x200) != 0 {
            -mag
        } else {
            mag
        }
    }
}

#[inline]
fn compute_keycode(fnum: u16, block: u8) -> u8 {
    let f11 = ((fnum >> 10) & 1) as u8;
    let f10 = ((fnum >> 9) & 1) as u8;
    let f9 = ((fnum >> 8) & 1) as u8;
    let f8 = ((fnum >> 7) & 1) as u8;
    let n3 = f11;
    let n2 = (f11 & (f10 | f9 | f8)) | ((1 - f11) & f10 & f9 & f8);
    ((block & 7) << 2) | (n3 << 1) | n2
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FmChannel {
    pub ops: [Operator; 4],
    pub fnum: u16,
    pub block: u8,
    pub fnum_hi_latch: u8,
    pub feedback: u8,
    pub algorithm: u8,
    pub pan_l: bool,
    pub pan_r: bool,
    pub ams: u8,
    pub fms: u8,
}

impl Default for FmChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl FmChannel {
    pub fn new() -> Self {
        Self {
            ops: [Operator::new(); 4],
            fnum: 0,
            block: 0,
            fnum_hi_latch: 0,
            feedback: 0,
            algorithm: 0,
            pan_l: true,
            pan_r: true,
            ams: 0,
            fms: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ym2612 {
    pub addr_latch: [u8; 2],
    pub channels: [FmChannel; 6],

    // Channel 3 Special Mode per-operator frequencies (ops 0, 1, 2; op 3 uses ch2 fnum/block)
    pub ch3_mode: u8,
    pub ch3_op_fnum: [u16; 3],
    pub ch3_op_block: [u8; 3],
    pub ch3_op_latch: [u8; 3],

    // Channel 6 PCM DAC
    pub dac_enabled: bool,
    pub dac_sample: u8,

    // LFO
    pub lfo_enabled: bool,
    pub lfo_rate: u8,
    pub lfo_counter: u32,
    pub lfo_step: u8,

    // Timers A & B
    pub timer_a_period: u16,
    pub timer_a_counter: u16,
    pub timer_a_load: bool,
    pub timer_a_enable: bool,
    pub timer_b_period: u8,
    pub timer_b_counter: u8,
    pub timer_b_sub: u8,
    pub timer_b_load: bool,
    pub timer_b_enable: bool,
    pub status: u8,

    // Envelope generator prescaler (ticks EG every 3 FM samples)
    pub eg_prescaler: u8,
    pub eg_counter: u32,
}

impl Default for Ym2612 {
    fn default() -> Self {
        Self::new()
    }
}

impl Ym2612 {
    pub fn new() -> Self {
        let _ = fm_tables();
        Self {
            addr_latch: [0; 2],
            channels: [FmChannel::new(); 6],
            ch3_mode: 0,
            ch3_op_fnum: [0; 3],
            ch3_op_block: [0; 3],
            ch3_op_latch: [0; 3],
            dac_enabled: false,
            dac_sample: 0x80,
            lfo_enabled: false,
            lfo_rate: 0,
            lfo_counter: 0,
            lfo_step: 0,
            timer_a_period: 0,
            timer_a_counter: 0,
            timer_a_load: false,
            timer_a_enable: false,
            timer_b_period: 0,
            timer_b_counter: 0,
            timer_b_sub: 0,
            timer_b_load: false,
            timer_b_enable: false,
            status: 0,
            eg_prescaler: 0,
            eg_counter: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Reads YM2612 status register (any port `0..=3` returns timer overflow flags in bits 1..0).
    pub fn read_status(&self) -> u8 {
        self.status & 0x03
    }

    /// Writes to YM2612 ports `0..=3` (`0=Addr0, 1=Data0, 2=Addr1, 3=Data1`).
    pub fn write_port(&mut self, port: u8, val: u8) {
        match port & 3 {
            0 => self.addr_latch[0] = val,
            1 => {
                let reg = self.addr_latch[0];
                self.write_reg(0, reg, val);
            }
            2 => self.addr_latch[1] = val,
            3 => {
                let reg = self.addr_latch[1];
                self.write_reg(1, reg, val);
            }
            _ => unreachable!(),
        }
    }

    fn write_reg(&mut self, part: usize, reg: u8, val: u8) {
        if part == 0 && reg < 0x30 {
            self.write_global_reg(reg, val);
            return;
        }
        if reg < 0x30 {
            return;
        }

        // Operator registers $30..$9E
        if reg <= 0x9F {
            let ch_local = (reg & 3) as usize;
            if ch_local == 3 {
                return;
            }
            let ch = part * 3 + ch_local;
            let op_idx = SLOT_MAP[((reg >> 2) & 3) as usize];
            let op = &mut self.channels[ch].ops[op_idx];
            match reg & 0xF0 {
                0x30 => {
                    op.dt1 = (val >> 4) & 7;
                    op.mul = val & 0x0F;
                }
                0x40 => op.tl = val & 0x7F,
                0x50 => {
                    op.rs = (val >> 6) & 3;
                    op.ar = val & 0x1F;
                }
                0x60 => {
                    op.am = (val & 0x80) != 0;
                    op.d1r = val & 0x1F;
                }
                0x70 => op.d2r = val & 0x1F,
                0x80 => {
                    op.sl = (val >> 4) & 0x0F;
                    op.rr = val & 0x0F;
                }
                0x90 => op.ssg_eg = val & 0x0F,
                _ => {}
            }
            return;
        }

        // Channel registers $A0..$B6
        let ch_local = (reg & 3) as usize;
        if ch_local == 3 {
            return;
        }
        let ch = part * 3 + ch_local;
        match reg & 0xFC {
            0xA0 => {
                // Commit latched high byte (`$A4`) together with low byte (`$A0`)!
                let hi = self.channels[ch].fnum_hi_latch;
                self.channels[ch].block = (hi >> 3) & 7;
                self.channels[ch].fnum = (u16::from(hi & 7) << 8) | u16::from(val);
            }
            0xA4 => {
                // Latch high byte only (does not take effect until `$A0` is written)
                self.channels[ch].fnum_hi_latch = val & 0x3F;
            }
            0xA8 if part == 0 => {
                // Ch3 Special Mode per-op commit: $A8->Op2(idx1), $A9->Op0(idx0), $AA->Op1(idx2)
                let op_slot = match ch_local {
                    0 => 2,
                    1 => 0,
                    _ => 1,
                };
                let hi = self.ch3_op_latch[op_slot];
                self.ch3_op_block[op_slot] = (hi >> 3) & 7;
                self.ch3_op_fnum[op_slot] = (u16::from(hi & 7) << 8) | u16::from(val);
            }
            0xAC if part == 0 => {
                let op_slot = match ch_local {
                    0 => 2,
                    1 => 0,
                    _ => 1,
                };
                self.ch3_op_latch[op_slot] = val & 0x3F;
            }
            0xB0 => {
                self.channels[ch].feedback = (val >> 3) & 7;
                self.channels[ch].algorithm = val & 7;
            }
            0xB4 => {
                self.channels[ch].pan_l = (val & 0x80) != 0;
                self.channels[ch].pan_r = (val & 0x40) != 0;
                self.channels[ch].ams = (val >> 4) & 3;
                self.channels[ch].fms = val & 7;
            }
            _ => {}
        }
    }

    fn write_global_reg(&mut self, reg: u8, val: u8) {
        match reg {
            0x22 => {
                self.lfo_enabled = (val & 0x08) != 0;
                self.lfo_rate = val & 0x07;
                if !self.lfo_enabled {
                    self.lfo_step = 0;
                }
            }
            0x24 => {
                self.timer_a_period = (self.timer_a_period & 0x0003) | (u16::from(val) << 2);
            }
            0x25 => {
                self.timer_a_period = (self.timer_a_period & 0x03FC) | u16::from(val & 3);
            }
            0x26 => {
                self.timer_b_period = val;
            }
            0x27 => {
                self.ch3_mode = (val >> 6) & 3;
                let prev_a = self.timer_a_load;
                let prev_b = self.timer_b_load;
                self.timer_a_load = (val & 0x01) != 0;
                self.timer_b_load = (val & 0x02) != 0;
                self.timer_a_enable = (val & 0x04) != 0;
                self.timer_b_enable = (val & 0x08) != 0;
                if self.timer_a_load && !prev_a {
                    self.timer_a_counter = self.timer_a_period;
                }
                if self.timer_b_load && !prev_b {
                    self.timer_b_counter = self.timer_b_period;
                    self.timer_b_sub = 0;
                }
                if (val & 0x10) != 0 {
                    self.status &= !0x01;
                }
                if (val & 0x20) != 0 {
                    self.status &= !0x02;
                }
            }
            0x28 => {
                let ch_bits = val & 7;
                let ch = match ch_bits {
                    0..=2 => ch_bits as usize,
                    4..=6 => (ch_bits - 1) as usize,
                    _ => return,
                };
                for op_idx in 0..4 {
                    let on = (val & (1 << (4 + op_idx))) != 0;
                    let (fnum, block) = self.channel_op_freq(ch, op_idx);
                    let kc = compute_keycode(fnum, block);
                    self.channels[ch].ops[op_idx].key_change(on, kc);
                }
            }
            0x2A => self.dac_sample = val,
            0x2B => self.dac_enabled = (val & 0x80) != 0,
            _ => {}
        }
    }

    #[inline]
    fn channel_op_freq(&self, ch: usize, op_idx: usize) -> (u16, u8) {
        if ch == 2 && self.ch3_mode != 0 && op_idx < 3 {
            (self.ch3_op_fnum[op_idx], self.ch3_op_block[op_idx])
        } else {
            (self.channels[ch].fnum, self.channels[ch].block)
        }
    }

    fn tick_timers(&mut self) {
        if self.timer_a_load {
            self.timer_a_counter = self.timer_a_counter.wrapping_add(1) & 0x3FF;
            if self.timer_a_counter == 0 {
                self.timer_a_counter = self.timer_a_period;
                if self.timer_a_enable {
                    self.status |= 0x01;
                }
            }
        }
        if self.timer_b_load {
            self.timer_b_sub = (self.timer_b_sub + 1) & 0x0F;
            if self.timer_b_sub == 0 {
                self.timer_b_counter = self.timer_b_counter.wrapping_add(1);
                if self.timer_b_counter == 0 {
                    self.timer_b_counter = self.timer_b_period;
                    if self.timer_b_enable {
                        self.status |= 0x02;
                    }
                }
            }
        }
    }

    fn tick_lfo(&mut self) {
        if !self.lfo_enabled {
            return;
        }
        self.lfo_counter += 1;
        let period = LFO_PERIODS[usize::from(self.lfo_rate & 7)];
        if self.lfo_counter >= period {
            self.lfo_counter = 0;
            self.lfo_step = (self.lfo_step + 1) & 0x7F;
        }
    }

    /// Advances the YM2612 by 1 native FM sample (`MCLK / 1008`) and returns stereo `(left, right)`.
    pub fn tick_sample(&mut self) -> (i32, i32) {
        self.tick_timers();
        self.tick_lfo();

        let run_eg = {
            self.eg_prescaler += 1;
            if self.eg_prescaler >= 3 {
                self.eg_prescaler = 0;
                self.eg_counter = self.eg_counter.wrapping_add(1);
                true
            } else {
                false
            }
        };

        let lfo_am_base = if self.lfo_enabled {
            let tri = if self.lfo_step < 64 {
                self.lfo_step
            } else {
                127 - self.lfo_step
            };
            u16::from(tri) << 1
        } else {
            0
        };

        let mut out_l = 0i32;
        let mut out_r = 0i32;

        for ch in 0..6 {
            let am_att = match self.channels[ch].ams {
                0 => 0,
                1 => lfo_am_base >> 3,
                2 => lfo_am_base >> 1,
                _ => lfo_am_base,
            };
            let pm_delta = if self.lfo_enabled && self.channels[ch].fms > 0 {
                let sign = if self.lfo_step < 64 { 1 } else { -1 };
                let mag = i32::from(self.channels[ch].fms);
                sign * ((mag * i32::from((self.lfo_step >> 2) & 7)) >> 2)
            } else {
                0
            };

            // Update phase and envelope generators for all 4 operators
            for op_idx in 0..4 {
                let (fnum, block) = self.channel_op_freq(ch, op_idx);
                let kc = compute_keycode(fnum, block);
                let op = &mut self.channels[ch].ops[op_idx];
                op.tick_phase(fnum, block, pm_delta);
                if run_eg {
                    op.tick_eg(self.eg_counter, kc);
                }
            }

            let sample = if ch == 5 && self.dac_enabled {
                // Channel 6 8-bit unsigned PCM DAC bypasses FM synthesis
                (i32::from(self.dac_sample) - 0x80) << 6
            } else {
                let fb = self.channels[ch].feedback;
                let alg = self.channels[ch].algorithm;
                let op0 = &mut self.channels[ch].ops[0];
                let fb_mod = if fb == 0 {
                    0
                } else {
                    (op0.prev_out[0] + op0.prev_out[1]) >> (10 - fb)
                };
                let o1 = op0.eval_output(fb_mod, am_att);
                op0.prev_out[1] = op0.prev_out[0];
                op0.prev_out[0] = o1;

                let ops = &self.channels[ch].ops;
                match alg {
                    0 => {
                        let o2 = ops[1].eval_output(o1 >> 1, am_att);
                        let o3 = ops[2].eval_output(o2 >> 1, am_att);
                        ops[3].eval_output(o3 >> 1, am_att)
                    }
                    1 => {
                        let o2 = ops[1].eval_output(0, am_att);
                        let o3 = ops[2].eval_output((o1 + o2) >> 1, am_att);
                        ops[3].eval_output(o3 >> 1, am_att)
                    }
                    2 => {
                        let o2 = ops[1].eval_output(0, am_att);
                        let o3 = ops[2].eval_output(o2 >> 1, am_att);
                        ops[3].eval_output((o1 + o3) >> 1, am_att)
                    }
                    3 => {
                        let o2 = ops[1].eval_output(o1 >> 1, am_att);
                        let o3 = ops[2].eval_output(0, am_att);
                        ops[3].eval_output((o2 + o3) >> 1, am_att)
                    }
                    4 => {
                        let o2 = ops[1].eval_output(o1 >> 1, am_att);
                        let o3 = ops[2].eval_output(0, am_att);
                        let o4 = ops[3].eval_output(o3 >> 1, am_att);
                        o2 + o4
                    }
                    5 => {
                        let o2 = ops[1].eval_output(o1 >> 1, am_att);
                        let o3 = ops[2].eval_output(o1 >> 1, am_att);
                        let o4 = ops[3].eval_output(o1 >> 1, am_att);
                        o2 + o3 + o4
                    }
                    6 => {
                        let o2 = ops[1].eval_output(o1 >> 1, am_att);
                        let o3 = ops[2].eval_output(0, am_att);
                        let o4 = ops[3].eval_output(0, am_att);
                        o2 + o3 + o4
                    }
                    _ => {
                        let o2 = ops[1].eval_output(0, am_att);
                        let o3 = ops[2].eval_output(0, am_att);
                        let o4 = ops[3].eval_output(0, am_att);
                        o1 + o2 + o3 + o4
                    }
                }
            };

            if self.channels[ch].pan_l {
                out_l += sample;
            }
            if self.channels[ch].pan_r {
                out_r += sample;
            }
        }

        (out_l, out_r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_p0(ym: &mut Ym2612, reg: u8, val: u8) {
        ym.write_port(0, reg);
        ym.write_port(1, val);
    }

    fn write_p1(ym: &mut Ym2612, reg: u8, val: u8) {
        ym.write_port(2, reg);
        ym.write_port(3, val);
    }

    #[test]
    fn freq_high_byte_latches_and_commits_only_on_a0_write() {
        let mut ym = Ym2612::new();
        write_p0(&mut ym, 0xA4, 0x22); // Block 4, Fnum high = 2
        assert_eq!(ym.channels[0].block, 0);
        assert_eq!(ym.channels[0].fnum, 0);

        write_p0(&mut ym, 0xA0, 0x69); // Commits block=4, fnum=0x269!
        assert_eq!(ym.channels[0].block, 4);
        assert_eq!(ym.channels[0].fnum, 0x269);
    }

    #[test]
    fn all_8_fm_algorithms_produce_nonzero_bounded_waveforms() {
        for alg in 0..8u8 {
            let mut ym = Ym2612::new();
            // Configure Ch0 all 4 operators with instant attack, active volume, MUL=1..4
            for (slot_idx, reg_off) in [0x00u8, 0x04, 0x08, 0x0C].iter().enumerate() {
                write_p0(&mut ym, 0x30 + reg_off, (slot_idx as u8) + 1); // MUL
                write_p0(&mut ym, 0x40 + reg_off, 0x10); // TL
                write_p0(&mut ym, 0x50 + reg_off, 0x1F); // AR = 31 (instant attack)
                write_p0(&mut ym, 0x60 + reg_off, 0x05); // D1R
                write_p0(&mut ym, 0x80 + reg_off, 0x2F); // SL=2, RR=15
            }
            write_p0(&mut ym, 0xB0, (5 << 3) | alg); // FB=5, ALG=alg
            write_p0(&mut ym, 0xB4, 0xC0); // L+R
            write_p0(&mut ym, 0xA4, 0x22);
            write_p0(&mut ym, 0xA0, 0x69);
            write_p0(&mut ym, 0x28, 0xF0); // Key on all 4 ops on Ch0

            let mut max_abs = 0i32;
            for _ in 0..256 {
                let (l, r) = ym.tick_sample();
                assert_eq!(l, r);
                max_abs = max_abs.max(l.abs());
            }
            assert!(max_abs > 100, "algorithm {alg} produced silent output");
        }
    }

    #[test]
    fn channel_6_dac_honors_enable_and_stereo_panning() {
        let mut ym = Ym2612::new();
        write_p0(&mut ym, 0x2B, 0x80); // Enable DAC
        write_p0(&mut ym, 0x2A, 0xC0); // +64 -> +4096
        write_p1(&mut ym, 0xB6, 0x80); // Left only
        let (l, r) = ym.tick_sample();
        assert_eq!(l, 4096);
        assert_eq!(r, 0);

        write_p1(&mut ym, 0xB6, 0x40); // Right only
        write_p0(&mut ym, 0x2A, 0x40); // -64 -> -4096
        let (l2, r2) = ym.tick_sample();
        assert_eq!(l2, 0);
        assert_eq!(r2, -4096);
    }

    #[test]
    fn timers_a_and_b_overflow_and_reset_status_bits() {
        let mut ym = Ym2612::new();
        // Timer A period = 1020 -> overflows after 4 ticks
        write_p0(&mut ym, 0x24, 0xFF);
        write_p0(&mut ym, 0x25, 0x00);
        // Timer B period = 255 -> overflows after 16 ticks
        write_p0(&mut ym, 0x26, 0xFF);
        // Load & enable both timers
        write_p0(&mut ym, 0x27, 0x0F);

        for _ in 0..4 {
            ym.tick_sample();
        }
        assert_eq!(ym.read_status() & 0x01, 0x01);
        assert_eq!(ym.read_status() & 0x02, 0x00);

        for _ in 0..12 {
            ym.tick_sample();
        }
        assert_eq!(ym.read_status() & 0x03, 0x03);

        // Reset both status bits via $27 bits 5..4
        write_p0(&mut ym, 0x27, 0x30);
        assert_eq!(ym.read_status(), 0x00);
    }

    #[test]
    fn channel_3_special_mode_uses_independent_operator_frequencies() {
        let mut ym = Ym2612::new();
        write_p0(&mut ym, 0x27, 0x40); // Ch3 special mode enabled
        write_p0(&mut ym, 0xAD, 0x1A); // Op0 latch
        write_p0(&mut ym, 0xA9, 0x34); // Op0 commit
        assert_eq!(ym.channel_op_freq(2, 0), (0x234, 3));
        assert_eq!(ym.channel_op_freq(2, 3), (0, 0));
    }
}
