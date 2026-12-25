//! Deterministic `SGMV` input replay format (`Blueprint 06`, `WO-009`).

use crate::rom::Region;
use crate::GenEmuError;

pub const SGMV_MAGIC: [u8; 4] = *b"SGMV";
pub const SGMV_VERSION: u32 = 1;
pub const SGMV_HEADER_BYTES: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SgmvReplay {
    pub version: u32,
    pub rom_crc32: u32,
    pub region: Region,
    pub frames: Vec<(u16, u16)>,
}

impl SgmvReplay {
    pub fn new(rom_crc32: u32, region: Region, frames: Vec<(u16, u16)>) -> Self {
        Self {
            version: SGMV_VERSION,
            rom_crc32,
            region,
            frames,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SGMV_HEADER_BYTES + self.frames.len() * 4);
        out.extend_from_slice(&SGMV_MAGIC);
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&self.rom_crc32.to_le_bytes());
        out.push(self.region as u8);
        out.extend_from_slice(&[0u8; 3]);
        for &(p1, p2) in &self.frames {
            out.extend_from_slice(&p1.to_le_bytes());
            out.extend_from_slice(&p2.to_le_bytes());
        }
        out
    }

    pub fn decode(data: &[u8], expected_rom_crc32: u32) -> Result<Self, GenEmuError> {
        if data.len() < SGMV_HEADER_BYTES {
            return Err(GenEmuError::InvalidSaveState("SGMV replay truncated"));
        }
        if data[0..4] != SGMV_MAGIC {
            return Err(GenEmuError::InvalidSaveState("SGMV bad magic header"));
        }
        let version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        if version != SGMV_VERSION {
            return Err(GenEmuError::InvalidSaveState("SGMV unsupported version"));
        }
        let rom_crc32 = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
        if rom_crc32 != expected_rom_crc32 {
            return Err(GenEmuError::InvalidSaveState("SGMV ROM CRC32 mismatch"));
        }
        let region = Region::from_byte(data[12])?;
        let body = &data[SGMV_HEADER_BYTES..];
        if !body.len().is_multiple_of(4) {
            return Err(GenEmuError::InvalidSaveState("SGMV unaligned frame stream"));
        }
        let mut frames = Vec::with_capacity(body.len() / 4);
        for chunk in body.as_chunks::<4>().0 {
            let p1 = u16::from_le_bytes([chunk[0], chunk[1]]);
            let p2 = u16::from_le_bytes([chunk[2], chunk[3]]);
            frames.push((p1, p2));
        }
        Ok(Self {
            version,
            rom_crc32,
            region,
            frames,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::buttons;

    #[test]
    fn sgmv_round_trip_and_validation() {
        let replay = SgmvReplay::new(
            0x1234_5678,
            Region::NtscU,
            vec![
                (buttons::START, 0),
                (buttons::RIGHT | buttons::A, buttons::UP),
            ],
        );
        let bytes = replay.encode();
        assert_eq!(bytes.len(), SGMV_HEADER_BYTES + 8);
        let decoded = SgmvReplay::decode(&bytes, 0x1234_5678).unwrap();
        assert_eq!(decoded, replay);

        assert!(SgmvReplay::decode(&bytes, 0xDEAD_BEEF).is_err());
        assert!(SgmvReplay::decode(&bytes[..10], 0x1234_5678).is_err());
    }
}
