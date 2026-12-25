//! Versioned binary save-state header (`SGEN`) with CRC32 integrity verification.

use crate::rom::{crc32_ieee, Region};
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
