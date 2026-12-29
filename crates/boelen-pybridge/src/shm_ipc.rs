//! Zero-copy Arrow/DLPack binary frame channel over [`ShmRegion`] (`F3-03`).

use boelen_platform::{ShmError, ShmRegion};
use boelen_rt::{BoelenMailDesc, PayloadFormat, PriorityLane};
use thiserror::Error;

pub const ARROW_FRAME_MAGIC: &[u8; 4] = b"BLNA";
pub const HEADER_SIZE: usize = 64 + 16; // 64B BoelenMailDesc + 16B Arrow/DLPack frame header
/// Hard upper bound on a single IPC frame payload (64 MiB) to prevent OOM DoS.
pub const MAX_FRAME_SIZE: usize = 64 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum ShmIpcError {
    #[error("shared memory error: {0}")]
    Shm(#[from] ShmError),
    #[error("invalid Arrow/DLPack frame magic")]
    BadMagic,
    #[error("unknown IPC payload format byte: {0}")]
    BadFormat(u8),
    #[error("frame payload exceeds SHM capacity or max frame size")]
    Overflow,
    #[error("frame torn during concurrent write (retry)")]
    TornRead,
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

    /// Write a 64-byte `BoelenMailDesc` + Arrow/DLPack frame header + raw bytes into SHM
    /// using an even/odd seqlock sequence in `desc.state_ver` (bytes 4..8 as u32 seq).
    pub fn write_frame(&mut self, fn_id: u32, frame: &ArrowShmFrame) -> Result<(), ShmIpcError> {
        if frame.payload.len() > MAX_FRAME_SIZE || frame.payload.len() > u32::MAX as usize {
            return Err(ShmIpcError::Overflow);
        }
        let total = HEADER_SIZE
            .checked_add(frame.payload.len())
            .ok_or(ShmIpcError::Overflow)?;
        if total > self.region.len() {
            return Err(ShmIpcError::Overflow);
        }

        // Bump sequence to odd (write in progress).
        let seq = self.region.load_u32_acquire(4).unwrap_or(0);
        let writing_seq = seq.wrapping_add(1) | 1;
        self.region.store_u32_release(4, writing_seq)?;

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
        let mut desc_bytes = desc.to_bytes();
        // Preserve our seqlock sequence in bytes 4..8 after writing payload.
        desc_bytes[4..8].copy_from_slice(&writing_seq.to_le_bytes());

        self.region.write_at(0, &desc_bytes)?;
        let mut fhdr = [0u8; 16];
        fhdr[0..4].copy_from_slice(ARROW_FRAME_MAGIC);
        fhdr[4] = frame.format as u8;
        fhdr[8..12].copy_from_slice(&frame.item_count.to_le_bytes());
        fhdr[12..16].copy_from_slice(&(frame.payload.len() as u32).to_le_bytes());
        self.region.write_at(64, &fhdr)?;
        self.region.write_at(HEADER_SIZE, &frame.payload)?;

        // Publish completed write with even sequence number (Release).
        let done_seq = writing_seq.wrapping_add(1);
        self.region.store_u32_release(4, done_seq)?;
        Ok(())
    }

    /// Read the 64-byte `BoelenMailDesc` and frame payload back from SHM.
    /// Validates magic, format byte, and bounds strictly *before* allocating payload.
    pub fn read_frame(&self) -> Result<(BoelenMailDesc, ArrowShmFrame), ShmIpcError> {
        let seq_before = self.region.load_u32_acquire(4)?;
        if seq_before & 1 != 0 {
            return Err(ShmIpcError::TornRead);
        }

        let mut desc_buf = [0u8; 64];
        self.region.read_at(0, &mut desc_buf)?;
        let desc = BoelenMailDesc::from_bytes(&desc_buf);

        let mut fhdr = [0u8; 16];
        self.region.read_at(64, &mut fhdr)?;
        if &fhdr[0..4] != ARROW_FRAME_MAGIC {
            return Err(ShmIpcError::BadMagic);
        }
        let format = match fhdr[4] {
            0 => PayloadFormat::Raw,
            1 => PayloadFormat::ArrowIpc,
            2 => PayloadFormat::DlPack,
            other => return Err(ShmIpcError::BadFormat(other)),
        };
        let item_count = u32::from_le_bytes(fhdr[8..12].try_into().unwrap());
        let len = u32::from_le_bytes(fhdr[12..16].try_into().unwrap()) as usize;
        if len > MAX_FRAME_SIZE {
            return Err(ShmIpcError::Overflow);
        }
        let end = HEADER_SIZE.checked_add(len).ok_or(ShmIpcError::Overflow)?;
        if end > self.region.len() {
            return Err(ShmIpcError::Overflow);
        }

        let mut payload = vec![0u8; len];
        self.region.read_at(HEADER_SIZE, &mut payload)?;

        let seq_after = self.region.load_u32_acquire(4)?;
        if seq_before != seq_after {
            return Err(ShmIpcError::TornRead);
        }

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

    #[test]
    fn rejects_oversized_length_before_allocating() {
        let name = format!("boelen_arrow_oom_{}", std::process::id());
        let mut writer = ShmIpcChannel::create(&name, 256).expect("create shm");
        let reader = ShmIpcChannel::open(&name, 256).expect("open shm");

        // Write valid header with absurd 0xFFFF_FFFF payload length.
        let mut fhdr = [0u8; 16];
        fhdr[0..4].copy_from_slice(ARROW_FRAME_MAGIC);
        fhdr[4] = 1;
        fhdr[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        writer.region.write_at(64, &fhdr).expect("write fhdr");
        writer.region.store_u32_release(4, 2).expect("seq");

        assert!(matches!(reader.read_frame(), Err(ShmIpcError::Overflow)));
    }

    #[test]
    fn rejects_unknown_format_byte() {
        let name = format!("boelen_arrow_fmt_{}", std::process::id());
        let mut writer = ShmIpcChannel::create(&name, 256).expect("create shm");
        let reader = ShmIpcChannel::open(&name, 256).expect("open shm");

        let mut fhdr = [0u8; 16];
        fhdr[0..4].copy_from_slice(ARROW_FRAME_MAGIC);
        fhdr[4] = 99;
        writer.region.write_at(64, &fhdr).expect("write fhdr");
        writer.region.store_u32_release(4, 2).expect("seq");

        assert!(matches!(
            reader.read_frame(),
            Err(ShmIpcError::BadFormat(99))
        ));
    }
}
