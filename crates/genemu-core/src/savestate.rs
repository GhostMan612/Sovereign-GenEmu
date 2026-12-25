//! Versioned binary save-state codec (`SGEN` v1) with atomic full-subsystem snapshot validation.

use crate::audio::psg::Psg;
use crate::audio::resampler::AudioResampler;
use crate::audio::ym2612::{EgPhase, FmChannel, Operator, Ym2612};
use crate::audio::z80::Z80;
use crate::bus::{MAX_SRAM_BYTES, WORK_RAM_BYTES, Z80_RAM_BYTES};
use crate::clock::{
    MasterClock, M68K_DIVIDER, NTSC_MCLK_HZ, PAL_MCLK_HZ, PSG_DIVIDER, YM2612_DIVIDER, Z80_DIVIDER,
};
use crate::cpu_m68k::M68k;
use crate::input::{ControllerPort, PadType};
use crate::rom::{crc32_ieee, Region};
use crate::vdp::{Vdp, CRAM_WORDS, VDP_REG_COUNT, VRAM_BYTES, VSRAM_WORDS};
use crate::GenEmuError;

pub const SAVESTATE_MAGIC: [u8; 4] = *b"SGEN";
pub const SAVESTATE_VERSION: u32 = 1;
pub const SAVESTATE_HEADER_BYTES: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveStateHeader {
    pub version: u32,
    pub region: Region,
    pub rom_crc32: u32,
    pub payload_len: u32,
    pub payload_crc32: u32,
}

impl SaveStateHeader {
    pub fn encode(&self, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(SAVESTATE_HEADER_BYTES + payload.len());
        out.extend_from_slice(&SAVESTATE_MAGIC);
        out.extend_from_slice(&self.version.to_le_bytes());
        out.push(self.region as u8);
        out.extend_from_slice(&[0u8; 3]);
        out.extend_from_slice(&self.rom_crc32.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&crc32_ieee(payload).to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    pub fn decode(data: &[u8], expected_rom_crc32: u32) -> Result<(Self, &[u8]), GenEmuError> {
        if data.len() < SAVESTATE_HEADER_BYTES {
            return Err(GenEmuError::InvalidSaveState("save state truncated"));
        }
        if data[0..4] != SAVESTATE_MAGIC {
            return Err(GenEmuError::InvalidSaveState("bad magic header"));
        }
        let version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        if version != SAVESTATE_VERSION {
            return Err(GenEmuError::InvalidSaveState(
                "unsupported save state version",
            ));
        }
        let region = Region::from_byte(data[8])?;
        if data[9..12] != [0, 0, 0] {
            return Err(GenEmuError::InvalidSaveState(
                "non-zero reserved header bytes",
            ));
        }
        let rom_crc32 = u32::from_le_bytes([data[12], data[13], data[14], data[15]]);
        if rom_crc32 != expected_rom_crc32 {
            return Err(GenEmuError::InvalidSaveState("ROM CRC32 mismatch"));
        }
        let payload_len = u32::from_le_bytes([data[16], data[17], data[18], data[19]]) as usize;
        let payload_crc32 = u32::from_le_bytes([data[20], data[21], data[22], data[23]]);

        let payload = &data[SAVESTATE_HEADER_BYTES..];
        if payload.len() != payload_len {
            return Err(GenEmuError::InvalidSaveState("payload length mismatch"));
        }
        if crc32_ieee(payload) != payload_crc32 {
            return Err(GenEmuError::InvalidSaveState("payload CRC32 mismatch"));
        }

        Ok((
            Self {
                version,
                region,
                rom_crc32,
                payload_len: payload_len as u32,
                payload_crc32,
            },
            payload,
        ))
    }
}

pub struct StateWriter {
    buf: Vec<u8>,
}

impl StateWriter {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
        }
    }

    pub fn push_u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    pub fn push_bool(&mut self, v: bool) {
        self.buf.push(u8::from(v));
    }
    pub fn push_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn push_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn push_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn push_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn push_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    pub fn push_slice(&mut self, s: &[u8]) {
        self.buf.extend_from_slice(s);
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
}

pub struct StateReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> StateReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    pub fn read_slice(&mut self, len: usize) -> Result<&'a [u8], GenEmuError> {
        if self.remaining() < len {
            return Err(GenEmuError::InvalidSaveState("payload truncated"));
        }
        let s = &self.buf[self.pos..self.pos + len];
        self.pos += len;
        Ok(s)
    }

    pub fn read_u8(&mut self) -> Result<u8, GenEmuError> {
        Ok(self.read_slice(1)?[0])
    }

    pub fn read_bool(&mut self) -> Result<bool, GenEmuError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(GenEmuError::InvalidSaveState(
                "invalid boolean discriminant",
            )),
        }
    }

    pub fn read_u16(&mut self) -> Result<u16, GenEmuError> {
        let s = self.read_slice(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }

    pub fn read_u32(&mut self) -> Result<u32, GenEmuError> {
        let s = self.read_slice(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    pub fn read_i32(&mut self) -> Result<i32, GenEmuError> {
        let s = self.read_slice(4)?;
        Ok(i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    pub fn read_u64(&mut self) -> Result<u64, GenEmuError> {
        let s = self.read_slice(8)?;
        Ok(u64::from_le_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    }

    pub fn read_f32(&mut self) -> Result<f32, GenEmuError> {
        Ok(f32::from_bits(self.read_u32()?))
    }
}

/// Complete decoded emulator snapshot validated before mutating live state (`AGENTS.md` Rule 6).
pub struct EmulatorSnapshot {
    pub frame_index: u64,
    pub active_width: usize,
    pub active_height: usize,
    pub clock: MasterClock,
    pub cpu: M68k,
    pub work_ram: Vec<u8>,
    pub z80_ram: Vec<u8>,
    pub z80_bus_req: bool,
    pub z80_in_reset: bool,
    pub z80_bank: u32,
    pub sram: Vec<u8>,
    pub sram_ctrl: u8,
    pub sram_dirty: bool,
    pub ssf2_banks: [u8; 8],
    pub exp_data: u8,
    pub exp_ctrl: u8,
    pub io_serial: [u8; 9],
    pub vdp: Vdp,
    pub z80: Z80,
    pub psg: Psg,
    pub ym2612: Ym2612,
    pub resampler: AudioResampler,
    pub ports: [ControllerPort; 2],
}

impl EmulatorSnapshot {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = StateWriter::with_capacity(WORK_RAM_BYTES + VRAM_BYTES + Z80_RAM_BYTES + 4096);

        // 1. Frame & MasterClock
        w.push_u64(self.frame_index);
        w.push_u16(self.active_width as u16);
        w.push_u16(self.active_height as u16);
        w.push_u64(self.clock.mclk_total);
        w.push_u32(self.clock.m68k_rem);
        w.push_u32(self.clock.z80_rem);
        w.push_u32(self.clock.fm_rem);
        w.push_u32(self.clock.psg_rem);

        // 2. M68k
        for r in self.cpu.d {
            w.push_u32(r);
        }
        for r in self.cpu.a {
            w.push_u32(r);
        }
        w.push_u32(self.cpu.usp);
        w.push_u32(self.cpu.ssp);
        w.push_u32(self.cpu.pc);
        w.push_u16(self.cpu.sr);
        w.push_u8(self.cpu.pending_irq);
        w.push_bool(self.cpu.stopped);
        w.push_bool(self.cpu.genesis_tas_quirk);
        w.push_u64(self.cpu.cycles);

        // 3. Bus / SRAM / SSF2
        w.push_slice(&self.work_ram);
        w.push_slice(&self.z80_ram);
        w.push_bool(self.z80_bus_req);
        w.push_bool(self.z80_in_reset);
        w.push_u32(self.z80_bank);
        w.push_u32(self.sram.len() as u32);
        w.push_slice(&self.sram);
        w.push_u8(self.sram_ctrl);
        w.push_bool(self.sram_dirty);
        w.push_slice(&self.ssf2_banks);
        w.push_u8(self.exp_data);
        w.push_u8(self.exp_ctrl);
        w.push_slice(&self.io_serial);

        // 4. VDP
        w.push_slice(&self.vdp.regs);
        w.push_slice(&self.vdp.vram);
        for c in self.vdp.cram {
            w.push_u16(c);
        }
        for v in self.vdp.vsram {
            w.push_u16(v);
        }
        w.push_bool(self.vdp.control_pending);
        w.push_u8(self.vdp.code);
        w.push_u16(self.vdp.addr);
        w.push_bool(self.vdp.dma_fill_pending);
        w.push_u32(self.vdp.dma_stall_m68k_cycles);
        w.push_bool(self.vdp.pal_mode);
        w.push_bool(self.vdp.in_vblank);
        w.push_bool(self.vdp.in_hblank);
        w.push_bool(self.vdp.odd_frame);
        w.push_bool(self.vdp.status_vint);
        w.push_bool(self.vdp.status_soverflow);
        w.push_bool(self.vdp.status_scollision);
        w.push_bool(self.vdp.vint_irq_pending);
        w.push_bool(self.vdp.hint_irq_pending);
        w.push_u8(self.vdp.hint_counter);
        w.push_u16(self.vdp.current_line);
        w.push_u8(self.vdp.current_h_counter);

        // 5. Z80
        w.push_slice(&[
            self.z80.a,
            self.z80.f,
            self.z80.b,
            self.z80.c,
            self.z80.d,
            self.z80.e,
            self.z80.h,
            self.z80.l,
            self.z80.a_alt,
            self.z80.f_alt,
            self.z80.b_alt,
            self.z80.c_alt,
            self.z80.d_alt,
            self.z80.e_alt,
            self.z80.h_alt,
            self.z80.l_alt,
        ]);
        w.push_u16(self.z80.ix);
        w.push_u16(self.z80.iy);
        w.push_u16(self.z80.sp);
        w.push_u16(self.z80.pc);
        w.push_u8(self.z80.i);
        w.push_u8(self.z80.r);
        w.push_bool(self.z80.iff1);
        w.push_bool(self.z80.iff2);
        w.push_u8(self.z80.im);
        w.push_bool(self.z80.halted);
        w.push_bool(self.z80.irq_line);
        w.push_bool(self.z80.ei_delay);
        w.push_u64(self.z80.cycles);

        // 6. PSG
        for t in self.psg.tone_reg {
            w.push_u16(t);
        }
        for c in self.psg.tone_counter {
            w.push_u16(c);
        }
        for pol in self.psg.tone_polarity {
            w.push_bool(pol);
        }
        w.push_slice(&self.psg.vol);
        w.push_u8(self.psg.noise_ctrl);
        w.push_u16(self.psg.noise_counter);
        w.push_bool(self.psg.noise_polarity);
        w.push_u16(self.psg.lfsr);
        w.push_u8(self.psg.latched_chan);
        w.push_bool(self.psg.latched_is_vol);

        // 7. YM2612
        w.push_slice(&self.ym2612.addr_latch);
        for ch in &self.ym2612.channels {
            for op in &ch.ops {
                w.push_u8(op.dt1);
                w.push_u8(op.mul);
                w.push_u8(op.tl);
                w.push_u8(op.rs);
                w.push_u8(op.ar);
                w.push_bool(op.am);
                w.push_u8(op.d1r);
                w.push_u8(op.d2r);
                w.push_u8(op.sl);
                w.push_u8(op.rr);
                w.push_u8(op.ssg_eg);
                w.push_u32(op.phase);
                w.push_u8(op.eg_phase as u8);
                w.push_u16(op.eg_level);
                w.push_bool(op.key_on);
                w.push_bool(op.ssg_invert);
                w.push_i32(op.prev_out[0]);
                w.push_i32(op.prev_out[1]);
            }
            w.push_u16(ch.fnum);
            w.push_u8(ch.block);
            w.push_u8(ch.fnum_hi_latch);
            w.push_u8(ch.feedback);
            w.push_u8(ch.algorithm);
            w.push_bool(ch.pan_l);
            w.push_bool(ch.pan_r);
            w.push_u8(ch.ams);
            w.push_u8(ch.fms);
        }
        w.push_u8(self.ym2612.ch3_mode);
        for f in self.ym2612.ch3_op_fnum {
            w.push_u16(f);
        }
        w.push_slice(&self.ym2612.ch3_op_block);
        w.push_slice(&self.ym2612.ch3_op_latch);
        w.push_bool(self.ym2612.dac_enabled);
        w.push_u8(self.ym2612.dac_sample);
        w.push_bool(self.ym2612.lfo_enabled);
        w.push_u8(self.ym2612.lfo_rate);
        w.push_u32(self.ym2612.lfo_counter);
        w.push_u8(self.ym2612.lfo_step);
        w.push_u16(self.ym2612.timer_a_period);
        w.push_u16(self.ym2612.timer_a_counter);
        w.push_bool(self.ym2612.timer_a_load);
        w.push_bool(self.ym2612.timer_a_enable);
        w.push_u8(self.ym2612.timer_b_period);
        w.push_u8(self.ym2612.timer_b_counter);
        w.push_u8(self.ym2612.timer_b_sub);
        w.push_bool(self.ym2612.timer_b_load);
        w.push_bool(self.ym2612.timer_b_enable);
        w.push_u8(self.ym2612.status);
        w.push_u8(self.ym2612.eg_prescaler);
        w.push_u32(self.ym2612.eg_counter);

        // 8. Resampler & DC Blocker
        w.push_u32(self.resampler.sample_rate);
        w.push_u64(self.resampler.mclk_hz);
        w.push_u64(self.resampler.phase_num);
        w.push_f32(self.resampler.dc_prev_in_l);
        w.push_f32(self.resampler.dc_prev_out_l);
        w.push_f32(self.resampler.dc_prev_in_r);
        w.push_f32(self.resampler.dc_prev_out_r);
        w.push_f32(self.resampler.last_l);
        w.push_f32(self.resampler.last_r);

        // 9. Controller Ports
        for port in self.ports {
            w.push_u8(port.pad_type as u8);
            w.push_u8(port.data_latch);
            w.push_u8(port.ctrl);
            w.push_u16(port.buttons);
            w.push_u8(port.step);
            w.push_u8(port.timeout_lines);
        }

        w.into_bytes()
    }

    pub fn decode(payload: &[u8]) -> Result<Self, GenEmuError> {
        let mut r = StateReader::new(payload);

        // 1. Frame & MasterClock
        let frame_index = r.read_u64()?;
        let active_width = usize::from(r.read_u16()?);
        let active_height = usize::from(r.read_u16()?);
        if active_width == 0 || active_width > 320 || active_height == 0 || active_height > 240 {
            return Err(GenEmuError::InvalidSaveState(
                "invalid active frame geometry",
            ));
        }
        let mclk_total = r.read_u64()?;
        let m68k_rem = r.read_u32()?;
        let z80_rem = r.read_u32()?;
        let fm_rem = r.read_u32()?;
        let psg_rem = r.read_u32()?;
        if m68k_rem >= M68K_DIVIDER
            || z80_rem >= Z80_DIVIDER
            || fm_rem >= YM2612_DIVIDER
            || psg_rem >= PSG_DIVIDER
        {
            return Err(GenEmuError::InvalidSaveState(
                "master clock remainder out of range",
            ));
        }
        let clock = MasterClock {
            mclk_total,
            m68k_rem,
            z80_rem,
            fm_rem,
            psg_rem,
        };

        // 2. M68k
        let mut d = [0u32; 8];
        for slot in &mut d {
            *slot = r.read_u32()?;
        }
        let mut a = [0u32; 8];
        for slot in &mut a {
            *slot = r.read_u32()?;
        }
        let usp = r.read_u32()?;
        let ssp = r.read_u32()?;
        let pc = r.read_u32()?;
        let sr = r.read_u16()?;
        let pending_irq = r.read_u8()?;
        let stopped = r.read_bool()?;
        let genesis_tas_quirk = r.read_bool()?;
        let cycles = r.read_u64()?;
        if pending_irq > 7 {
            return Err(GenEmuError::InvalidSaveState(
                "M68k pending_irq out of range",
            ));
        }
        let cpu = M68k {
            d,
            a,
            usp,
            ssp,
            pc,
            sr,
            pending_irq,
            stopped,
            genesis_tas_quirk,
            cycles,
        };

        // 3. Bus / SRAM / SSF2
        let work_ram = r.read_slice(WORK_RAM_BYTES)?.to_vec();
        let z80_ram = r.read_slice(Z80_RAM_BYTES)?.to_vec();
        let z80_bus_req = r.read_bool()?;
        let z80_in_reset = r.read_bool()?;
        let z80_bank = r.read_u32()? & 0x1FF;
        let sram_len = r.read_u32()? as usize;
        if sram_len > MAX_SRAM_BYTES {
            return Err(GenEmuError::InvalidSaveState("SRAM payload exceeds 64 KB"));
        }
        let sram = r.read_slice(sram_len)?.to_vec();
        let sram_ctrl = r.read_u8()?;
        let sram_dirty = r.read_bool()?;
        let mut ssf2_banks = [0u8; 8];
        ssf2_banks.copy_from_slice(r.read_slice(8)?);
        let exp_data = r.read_u8()?;
        let exp_ctrl = r.read_u8()?;
        let mut io_serial = [0u8; 9];
        io_serial.copy_from_slice(r.read_slice(9)?);

        // 4. VDP
        let mut vdp_regs = [0u8; VDP_REG_COUNT];
        vdp_regs.copy_from_slice(r.read_slice(VDP_REG_COUNT)?);
        let vram = r.read_slice(VRAM_BYTES)?.to_vec();
        let mut cram = [0u16; CRAM_WORDS];
        for c in &mut cram {
            *c = r.read_u16()?;
        }
        let mut vsram = [0u16; VSRAM_WORDS];
        for v in &mut vsram {
            *v = r.read_u16()?;
        }
        let control_pending = r.read_bool()?;
        let vdp_code = r.read_u8()?;
        let vdp_addr = r.read_u16()?;
        let dma_fill_pending = r.read_bool()?;
        let dma_stall_m68k_cycles = r.read_u32()?;
        let pal_mode = r.read_bool()?;
        let in_vblank = r.read_bool()?;
        let in_hblank = r.read_bool()?;
        let odd_frame = r.read_bool()?;
        let status_vint = r.read_bool()?;
        let status_soverflow = r.read_bool()?;
        let status_scollision = r.read_bool()?;
        let vint_irq_pending = r.read_bool()?;
        let hint_irq_pending = r.read_bool()?;
        let hint_counter = r.read_u8()?;
        let current_line = r.read_u16()?;
        let current_h_counter = r.read_u8()?;
        if vdp_code > 0x3F || current_line > 313 {
            return Err(GenEmuError::InvalidSaveState(
                "VDP state field out of range",
            ));
        }
        let vdp = Vdp {
            vram,
            cram,
            vsram,
            regs: vdp_regs,
            control_pending,
            code: vdp_code,
            addr: vdp_addr,
            dma_fill_pending,
            dma_stall_m68k_cycles,
            pal_mode,
            in_vblank,
            in_hblank,
            odd_frame,
            status_vint,
            status_soverflow,
            status_scollision,
            vint_irq_pending,
            hint_irq_pending,
            hint_counter,
            current_line,
            current_h_counter,
        };

        // 5. Z80
        let z80 = Z80 {
            a: r.read_u8()?,
            f: r.read_u8()?,
            b: r.read_u8()?,
            c: r.read_u8()?,
            d: r.read_u8()?,
            e: r.read_u8()?,
            h: r.read_u8()?,
            l: r.read_u8()?,
            a_alt: r.read_u8()?,
            f_alt: r.read_u8()?,
            b_alt: r.read_u8()?,
            c_alt: r.read_u8()?,
            d_alt: r.read_u8()?,
            e_alt: r.read_u8()?,
            h_alt: r.read_u8()?,
            l_alt: r.read_u8()?,
            ix: r.read_u16()?,
            iy: r.read_u16()?,
            sp: r.read_u16()?,
            pc: r.read_u16()?,
            i: r.read_u8()?,
            r: r.read_u8()?,
            iff1: r.read_bool()?,
            iff2: r.read_bool()?,
            im: r.read_u8()?,
            halted: r.read_bool()?,
            irq_line: r.read_bool()?,
            ei_delay: r.read_bool()?,
            cycles: r.read_u64()?,
        };

        if z80.im > 2 {
            return Err(GenEmuError::InvalidSaveState("invalid Z80 interrupt mode"));
        }

        // 6. PSG
        let mut tone_reg = [0u16; 3];
        for t in &mut tone_reg {
            *t = r.read_u16()?;
        }
        let mut tone_counter = [0u16; 3];
        for c in &mut tone_counter {
            *c = r.read_u16()?;
        }
        let mut tone_polarity = [true; 3];
        for pol in &mut tone_polarity {
            *pol = r.read_bool()?;
        }
        let mut vol = [0u8; 4];
        vol.copy_from_slice(r.read_slice(4)?);
        let noise_ctrl = r.read_u8()?;
        let noise_counter = r.read_u16()?;
        let noise_polarity = r.read_bool()?;
        let lfsr = r.read_u16()?;
        let latched_chan = r.read_u8()?;
        let latched_is_vol = r.read_bool()?;
        if latched_chan >= 4 || vol.iter().any(|&v| v > 0x0F) {
            return Err(GenEmuError::InvalidSaveState(
                "PSG state field out of range",
            ));
        }
        let psg = Psg {
            tone_reg,
            tone_counter,
            tone_polarity,
            vol,
            noise_ctrl,
            noise_counter,
            noise_polarity,
            lfsr,
            latched_chan,
            latched_is_vol,
        };

        // 7. YM2612
        let mut addr_latch = [0u8; 2];
        addr_latch.copy_from_slice(r.read_slice(2)?);
        let mut channels = [FmChannel::new(); 6];
        for ch in &mut channels {
            for op in &mut ch.ops {
                let dt1 = r.read_u8()?;
                let mul = r.read_u8()?;
                let tl = r.read_u8()?;
                let rs = r.read_u8()?;
                let ar = r.read_u8()?;
                let am = r.read_bool()?;
                let d1r = r.read_u8()?;
                let d2r = r.read_u8()?;
                let sl = r.read_u8()?;
                let rr = r.read_u8()?;
                let ssg_eg = r.read_u8()?;
                let phase = r.read_u32()?;
                let eg_phase = EgPhase::from_byte(r.read_u8()?)
                    .ok_or(GenEmuError::InvalidSaveState("invalid YM2612 EG phase"))?;
                let eg_level = r.read_u16()?;
                let key_on = r.read_bool()?;
                let ssg_invert = r.read_bool()?;
                let prev_out = [r.read_i32()?, r.read_i32()?];
                if dt1 > 7
                    || mul > 15
                    || tl > 127
                    || rs > 3
                    || ar > 31
                    || d1r > 31
                    || d2r > 31
                    || sl > 15
                    || rr > 15
                    || ssg_eg > 15
                    || eg_level > 0x03FF
                {
                    return Err(GenEmuError::InvalidSaveState(
                        "YM2612 operator field out of range",
                    ));
                }
                *op = Operator {
                    dt1,
                    mul,
                    tl,
                    rs,
                    ar,
                    am,
                    d1r,
                    d2r,
                    sl,
                    rr,
                    ssg_eg,
                    phase,
                    eg_phase,
                    eg_level,
                    key_on,
                    ssg_invert,
                    prev_out,
                };
            }
            ch.fnum = r.read_u16()?;
            ch.block = r.read_u8()?;
            ch.fnum_hi_latch = r.read_u8()?;
            ch.feedback = r.read_u8()?;
            ch.algorithm = r.read_u8()?;
            ch.pan_l = r.read_bool()?;
            ch.pan_r = r.read_bool()?;
            ch.ams = r.read_u8()?;
            ch.fms = r.read_u8()?;
            if ch.fnum > 0x07FF
                || ch.block > 7
                || ch.feedback > 7
                || ch.algorithm > 7
                || ch.ams > 3
                || ch.fms > 7
            {
                return Err(GenEmuError::InvalidSaveState(
                    "YM2612 channel field out of range",
                ));
            }
        }
        let ch3_mode = r.read_u8()?;
        let mut ch3_op_fnum = [0u16; 3];
        for f in &mut ch3_op_fnum {
            *f = r.read_u16()?;
            if *f > 0x07FF {
                return Err(GenEmuError::InvalidSaveState(
                    "YM2612 ch3 fnum out of range",
                ));
            }
        }
        let mut ch3_op_block = [0u8; 3];
        ch3_op_block.copy_from_slice(r.read_slice(3)?);
        if ch3_op_block.iter().any(|&b| b > 7) {
            return Err(GenEmuError::InvalidSaveState(
                "YM2612 ch3 block out of range",
            ));
        }
        let mut ch3_op_latch = [0u8; 3];
        ch3_op_latch.copy_from_slice(r.read_slice(3)?);
        let dac_enabled = r.read_bool()?;
        let dac_sample = r.read_u8()?;
        let lfo_enabled = r.read_bool()?;
        let lfo_rate = r.read_u8()?;
        let lfo_counter = r.read_u32()?;
        let lfo_step = r.read_u8()?;
        let timer_a_period = r.read_u16()?;
        let timer_a_counter = r.read_u16()?;
        let timer_a_load = r.read_bool()?;
        let timer_a_enable = r.read_bool()?;
        let timer_b_period = r.read_u8()?;
        let timer_b_counter = r.read_u8()?;
        let timer_b_sub = r.read_u8()?;
        let timer_b_load = r.read_bool()?;
        let timer_b_enable = r.read_bool()?;
        let status = r.read_u8()?;
        let eg_prescaler = r.read_u8()?;
        let eg_counter = r.read_u32()?;
        if lfo_rate > 7 || lfo_step > 127 || eg_prescaler > 3 {
            return Err(GenEmuError::InvalidSaveState(
                "YM2612 global field out of range",
            ));
        }
        let ym2612 = Ym2612 {
            addr_latch,
            channels,
            ch3_mode,
            ch3_op_fnum,
            ch3_op_block,
            ch3_op_latch,
            dac_enabled,
            dac_sample,
            lfo_enabled,
            lfo_rate,
            lfo_counter,
            lfo_step,
            timer_a_period,
            timer_a_counter,
            timer_a_load,
            timer_a_enable,
            timer_b_period,
            timer_b_counter,
            timer_b_sub,
            timer_b_load,
            timer_b_enable,
            status,
            eg_prescaler,
            eg_counter,
        };

        // 8. Resampler
        let sample_rate = r.read_u32()?;
        let mclk_hz = r.read_u64()?;
        let phase_num = r.read_u64()?;
        let dc_prev_in_l = r.read_f32()?;
        let dc_prev_out_l = r.read_f32()?;
        let dc_prev_in_r = r.read_f32()?;
        let dc_prev_out_r = r.read_f32()?;
        let last_l = r.read_f32()?;
        let last_r = r.read_f32()?;
        if !(8_000..=192_000).contains(&sample_rate)
            || (mclk_hz != NTSC_MCLK_HZ && mclk_hz != PAL_MCLK_HZ)
            || phase_num >= mclk_hz
            || !dc_prev_in_l.is_finite()
            || !dc_prev_out_l.is_finite()
            || !dc_prev_in_r.is_finite()
            || !dc_prev_out_r.is_finite()
            || !last_l.is_finite()
            || !last_r.is_finite()
        {
            return Err(GenEmuError::InvalidSaveState(
                "audio resampler state out of range",
            ));
        }
        let resampler = AudioResampler {
            sample_rate,
            mclk_hz,
            phase_num,
            dc_prev_in_l,
            dc_prev_out_l,
            dc_prev_in_r,
            dc_prev_out_r,
            last_l,
            last_r,
        };

        // 9. Controller Ports
        let mut ports = [ControllerPort::default(); 2];
        for port in &mut ports {
            *port = ControllerPort {
                pad_type: PadType::from_byte(r.read_u8()?)?,
                data_latch: r.read_u8()?,
                ctrl: r.read_u8()?,
                buttons: r.read_u16()?,
                step: r.read_u8()?,
                timeout_lines: r.read_u8()?,
            };
        }

        if r.remaining() != 0 {
            return Err(GenEmuError::InvalidSaveState("trailing bytes in payload"));
        }

        Ok(Self {
            frame_index,
            active_width,
            active_height,
            clock,
            cpu,
            work_ram,
            z80_ram,
            z80_bus_req,
            z80_in_reset,
            z80_bank,
            sram,
            sram_ctrl,
            sram_dirty,
            ssf2_banks,
            exp_data,
            exp_ctrl,
            io_serial,
            vdp,
            z80,
            psg,
            ym2612,
            resampler,
            ports,
        })
    }
}
