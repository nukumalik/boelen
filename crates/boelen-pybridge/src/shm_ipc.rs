//! Zero-copy Arrow/DLPack binary frame channel over [`ShmRegion`] (`F3-03`).

use boelen_platform::{ShmError, ShmRegion};
use boelen_rt::{BoelenMailDesc, PayloadFormat, PriorityLane};
use thiserror::Error;

pub const ARROW_FRAME_MAGIC: &[u8; 4] = b"BLNA";
pub const HEADER_SIZE: usize = 64 + 16; // 64B BoelenMailDesc + 16B Arrow/DLPack frame header

#[derive(Debug, Error)]
pub enum ShmIpcError {
    #[error("shared memory error: {0}")]
    Shm(#[from] ShmError),
    #[error("invalid Arrow/DLPack frame magic")]
    BadMagic,
    #[error("frame payload exceeds SHM capacity")]
    Overflow,
}

/// Compact Arrow/DLPack-compatible binary frame header written inside `ShmRegion`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrowShmFrame {
    pub format: PayloadFormat,
    pub item_count: u32,
    pub payload: Vec<u8>,
}

/// Zero-copy shared-memory IPC channel pairing a 64-byte `BoelenMailDesc` with payload bytes.
pub struct ShmIpcChannel {
    region: ShmRegion,
}

impl ShmIpcChannel {
    pub fn create(name: &str, capacity: usize) -> Result<Self, ShmIpcError> {
        let region = ShmRegion::create(name, capacity.max(HEADER_SIZE + 64))?;
        Ok(Self { region })
    }

    pub fn open(name: &str, capacity: usize) -> Result<Self, ShmIpcError> {
        let region = ShmRegion::open(name, capacity.max(HEADER_SIZE + 64))?;
        Ok(Self { region })
    }

    pub fn name(&self) -> &str {
        self.region.name()
    }

    /// Write a 64-byte `BoelenMailDesc` + Arrow/DLPack frame header + raw bytes into SHM.
    pub fn write_frame(&mut self, fn_id: u32, frame: &ArrowShmFrame) -> Result<(), ShmIpcError> {
        let total = HEADER_SIZE + frame.payload.len();
        if total > self.region.len() {
            return Err(ShmIpcError::Overflow);
        }
        let mut desc = BoelenMailDesc::new(
            fn_id,
            PriorityLane::Normal,
            frame.item_count > 1,
            frame.format,
            0,
            1,
        );
        desc.in_offset = HEADER_SIZE as u64;
        desc.in_len = frame.payload.len() as u64;

        self.region.write_at(0, &desc.to_bytes())?;
        let mut fhdr = [0u8; 16];
        fhdr[0..4].copy_from_slice(ARROW_FRAME_MAGIC);
        fhdr[4] = frame.format as u8;
        fhdr[8..12].copy_from_slice(&frame.item_count.to_le_bytes());
        fhdr[12..16].copy_from_slice(&(frame.payload.len() as u32).to_le_bytes());
        self.region.write_at(64, &fhdr)?;
        self.region.write_at(HEADER_SIZE, &frame.payload)?;
        Ok(())
    }

    /// Read the 64-byte `BoelenMailDesc` and frame payload back from SHM.
    pub fn read_frame(&self) -> Result<(BoelenMailDesc, ArrowShmFrame), ShmIpcError> {
        let mut desc_buf = [0u8; 64];
        self.region.read_at(0, &mut desc_buf)?;
        let desc = BoelenMailDesc::from_bytes(&desc_buf);

        let mut fhdr = [0u8; 16];
        self.region.read_at(64, &mut fhdr)?;
        if &fhdr[0..4] != ARROW_FRAME_MAGIC {
            return Err(ShmIpcError::BadMagic);
        }
        let format = match fhdr[4] {
            1 => PayloadFormat::ArrowIpc,
            2 => PayloadFormat::DlPack,
            _ => PayloadFormat::Raw,
        };
        let item_count = u32::from_le_bytes(fhdr[8..12].try_into().unwrap());
        let len = u32::from_le_bytes(fhdr[12..16].try_into().unwrap()) as usize;
        let mut payload = vec![0u8; len];
        self.region.read_at(HEADER_SIZE, &mut payload)?;
        Ok((
            desc,
            ArrowShmFrame {
                format,
                item_count,
                payload,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn arrow_zero_copy() {
        let name = format!("boelen_arrow_ipc_{}", std::process::id());
        let mut writer = ShmIpcChannel::create(&name, 8192).expect("create shm ipc");
        let reader = ShmIpcChannel::open(&name, 8192).expect("open shm ipc");

        let values: Vec<f64> = (0..64).map(|i| i as f64 * 1.5).collect();
        let mut bytes = Vec::with_capacity(values.len() * 8);
        for v in &values {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let frame = ArrowShmFrame {
            format: PayloadFormat::ArrowIpc,
            item_count: values.len() as u32,
            payload: bytes,
        };

        let start = Instant::now();
        for _ in 0..1000 {
            writer.write_frame(7, &frame).expect("write frame");
            let (desc, got) = reader.read_frame().expect("read frame");
            assert_eq!(desc.fn_id(), 7);
            assert_eq!(got.item_count, 64);
            assert_eq!(got.format, PayloadFormat::ArrowIpc);
        }
        let avg_us = start.elapsed().as_micros() as f64 / 1000.0;
        assert!(avg_us < 100.0, "average roundtrip {avg_us:.2} us >= 100 us");
    }
}
