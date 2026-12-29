//! Byte-level `BoelenMailDesc` (64 bytes, cache-line-aligned) and lock-free bounded MPMC
//! mailbox ring (Vyukov per-slot sequence protocol, `F3-01`).

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub const MAIL_MAGIC_VER: u64 = 0x424C_4E31_0000_0000; // "BLN1"
pub const MAIL_STATE_MASK: u64 = 0xFF;

pub const MAIL_STATE_EMPTY: u64 = 0;
pub const MAIL_STATE_QUEUED: u64 = 1;
pub const MAIL_STATE_CLAIMED: u64 = 2;
pub const MAIL_STATE_DONE: u64 = 3;
pub const MAIL_STATE_ABORTED: u64 = 4;
pub const MAIL_STATE_CRASHED: u64 = 5;

/// Priority lane encoded in `fn_flags`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PriorityLane {
    Normal = 0,
    High = 1,
    Batch = 2,
}

/// Payload format encoded in `fn_flags`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PayloadFormat {
    Raw = 0,
    ArrowIpc = 1,
    DlPack = 2,
}

/// Pack 48-bit `trace_id` and 16-bit `caller_span` into the 8-byte `trace_span` field.
pub const fn pack_trace_span(trace_id: u64, caller_span: u16) -> u64 {
    ((trace_id & 0x0000_FFFF_FFFF_FFFF) << 16) | (caller_span as u64)
}

/// Unpack 8-byte `trace_span` into `(trace_id, caller_span)`.
pub const fn unpack_trace_span(trace_span: u64) -> (u64, u16) {
    (trace_span >> 16, (trace_span & 0xFFFF) as u16)
}

/// 64-byte cache-line-aligned mailbox descriptor (spec §11.2).
#[repr(C, align(64))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoelenMailDesc {
    /// Offset `0..8`: Magic tag + protocol version + atomic state.
    pub state_ver: u64,
    /// Offset `8..16`: 8-byte causal tracing (48-bit `trace_id` + 16-bit `caller_span`).
    pub trace_span: u64,
    /// Offset `16..24`: Request Epoch Region Arena ID.
    pub epoch_id: u64,
    /// Offset `24..32`: Function ID, priority lane, batch flag, payload format.
    pub fn_flags: u64,
    /// Offset `32..40`: Input byte offset in Shared Memory.
    pub in_offset: u64,
    /// Offset `40..48`: Input byte length (or item count when batched).
    pub in_len: u64,
    /// Offset `48..56`: Output byte offset in Shared Memory.
    pub out_offset: u64,
    /// Offset `56..64`: Output byte length (`DONE`) or compact error code (`ABORTED`/`CRASHED`).
    pub out_len_err: u64,
}

const _: () = {
    assert!(std::mem::size_of::<BoelenMailDesc>() == 64);
    assert!(std::mem::align_of::<BoelenMailDesc>() == 64);
};

impl BoelenMailDesc {
    pub fn new(
        fn_id: u32,
        lane: PriorityLane,
        batch: bool,
        format: PayloadFormat,
        trace_span: u64,
        epoch_id: u64,
    ) -> Self {
        let mut flags = fn_id as u64;
        flags |= (lane as u64) << 32;
        if batch {
            flags |= 1u64 << 40;
        }
        flags |= (format as u64) << 48;
        Self {
            state_ver: MAIL_MAGIC_VER | MAIL_STATE_QUEUED,
            trace_span,
            epoch_id,
            fn_flags: flags,
            in_offset: 0,
            in_len: 0,
            out_offset: 0,
            out_len_err: 0,
        }
    }

    pub fn state(&self) -> u64 {
        self.state_ver & MAIL_STATE_MASK
    }

    pub fn set_state(&mut self, state: u64) {
        self.state_ver = MAIL_MAGIC_VER | (state & MAIL_STATE_MASK);
    }

    pub fn fn_id(&self) -> u32 {
        (self.fn_flags & 0xFFFF_FFFF) as u32
    }

    pub fn is_batch(&self) -> bool {
        ((self.fn_flags >> 40) & 1) == 1
    }

    pub fn to_bytes(self) -> [u8; 64] {
        let mut buf = [0u8; 64];
        buf[0..8].copy_from_slice(&self.state_ver.to_le_bytes());
        buf[8..16].copy_from_slice(&self.trace_span.to_le_bytes());
        buf[16..24].copy_from_slice(&self.epoch_id.to_le_bytes());
        buf[24..32].copy_from_slice(&self.fn_flags.to_le_bytes());
        buf[32..40].copy_from_slice(&self.in_offset.to_le_bytes());
        buf[40..48].copy_from_slice(&self.in_len.to_le_bytes());
        buf[48..56].copy_from_slice(&self.out_offset.to_le_bytes());
        buf[56..64].copy_from_slice(&self.out_len_err.to_le_bytes());
        buf
    }

    pub fn from_bytes(buf: &[u8; 64]) -> Self {
        Self {
            state_ver: u64::from_le_bytes(buf[0..8].try_into().unwrap()),
            trace_span: u64::from_le_bytes(buf[8..16].try_into().unwrap()),
            epoch_id: u64::from_le_bytes(buf[16..24].try_into().unwrap()),
            fn_flags: u64::from_le_bytes(buf[24..32].try_into().unwrap()),
            in_offset: u64::from_le_bytes(buf[32..40].try_into().unwrap()),
            in_len: u64::from_le_bytes(buf[40..48].try_into().unwrap()),
            out_offset: u64::from_le_bytes(buf[48..56].try_into().unwrap()),
            out_len_err: u64::from_le_bytes(buf[56..64].try_into().unwrap()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailboxError {
    Full,
    Empty,
}

struct MailboxSlot {
    seq: AtomicUsize,
    state: AtomicU64,
    data: UnsafeCell<BoelenMailDesc>,
}

// SAFETY: Access to `data` is strictly serialized by the Vyukov `seq` protocol:
// a producer exclusively owns `data` after advancing `enqueue_pos` (when `seq == pos`)
// until it stores `seq = pos + 1` (Release); a consumer exclusively reads `data` after
// advancing `dequeue_pos` (when `seq == pos + 1`) until it stores `seq = pos + cap` (Release).
unsafe impl Sync for MailboxSlot {}
unsafe impl Send for MailboxSlot {}

/// Lock-free bounded MPMC mailbox slot ring using Vyukov per-slot sequence atomics.
pub struct MailboxRing {
    slots: Box<[MailboxSlot]>,
    enqueue_pos: AtomicUsize,
    dequeue_pos: AtomicUsize,
    capacity: usize,
}

impl MailboxRing {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(2).next_power_of_two();
        let empty = BoelenMailDesc {
            state_ver: MAIL_MAGIC_VER | MAIL_STATE_EMPTY,
            trace_span: 0,
            epoch_id: 0,
            fn_flags: 0,
            in_offset: 0,
            in_len: 0,
            out_offset: 0,
            out_len_err: 0,
        };
        let slots = (0..cap)
            .map(|i| MailboxSlot {
                seq: AtomicUsize::new(i),
                state: AtomicU64::new(MAIL_STATE_EMPTY),
                data: UnsafeCell::new(empty),
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            slots,
            enqueue_pos: AtomicUsize::new(0),
            dequeue_pos: AtomicUsize::new(0),
            capacity: cap,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Push a descriptor into the next available slot (returns `Err(Full)` for backpressure).
    pub fn push(&self, mut desc: BoelenMailDesc) -> Result<usize, MailboxError> {
        let mask = self.capacity - 1;
        let mut pos = self.enqueue_pos.load(Ordering::Relaxed);
        loop {
            let idx = pos & mask;
            let slot = &self.slots[idx];
            let seq = slot.seq.load(Ordering::Acquire);
            let diff = (seq as isize).wrapping_sub(pos as isize);
            if diff == 0 {
                match self.enqueue_pos.compare_exchange_weak(
                    pos,
                    pos.wrapping_add(1),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => {
                        desc.set_state(MAIL_STATE_QUEUED);
                        // SAFETY: we exclusively claimed this slot for generation `pos`.
                        unsafe {
                            *slot.data.get() = desc;
                        }
                        slot.state.store(MAIL_STATE_QUEUED, Ordering::Release);
                        slot.seq.store(pos.wrapping_add(1), Ordering::Release);
                        return Ok(idx);
                    }
                    Err(actual) => pos = actual,
                }
            } else if diff < 0 {
                return Err(MailboxError::Full);
            } else {
                pos = self.enqueue_pos.load(Ordering::Relaxed);
            }
        }
    }

    /// Claim the next queued descriptor (`QUEUED` -> `CLAIMED`) and release the slot for reuse.
    pub fn claim(&self) -> Result<(usize, BoelenMailDesc), MailboxError> {
        let mask = self.capacity - 1;
        let mut pos = self.dequeue_pos.load(Ordering::Relaxed);
        loop {
            let idx = pos & mask;
            let slot = &self.slots[idx];
            let seq = slot.seq.load(Ordering::Acquire);
            let diff = (seq as isize).wrapping_sub(pos.wrapping_add(1) as isize);
            if diff == 0 {
                match self.dequeue_pos.compare_exchange_weak(
                    pos,
                    pos.wrapping_add(1),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => {
                        // SAFETY: `seq == pos + 1` Acquire guarantees producer finished writing.
                        let mut desc = unsafe { *slot.data.get() };
                        desc.set_state(MAIL_STATE_CLAIMED);
                        slot.state.store(MAIL_STATE_CLAIMED, Ordering::Release);
                        slot.seq
                            .store(pos.wrapping_add(self.capacity), Ordering::Release);
                        return Ok((idx, desc));
                    }
                    Err(actual) => pos = actual,
                }
            } else if diff < 0 {
                return Err(MailboxError::Empty);
            } else {
                pos = self.dequeue_pos.load(Ordering::Relaxed);
            }
        }
    }

    /// Mark a slot state (`DONE`, `ABORTED`, or `CRASHED`) for observability.
    pub fn complete_slot(&self, idx: usize, state: u64, _out_len_err: u64) {
        if idx >= self.capacity {
            return;
        }
        self.slots[idx].state.store(state, Ordering::Release);
    }

    pub fn slot_state(&self, idx: usize) -> u64 {
        self.slots[idx].state.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn mail_desc_layout_and_roundtrip() {
        assert_eq!(std::mem::size_of::<BoelenMailDesc>(), 64);
        assert_eq!(std::mem::align_of::<BoelenMailDesc>(), 64);
        let span = pack_trace_span(0x1234_5678_9ABC, 42);
        assert_eq!(unpack_trace_span(span), (0x1234_5678_9ABC, 42));

        let desc = BoelenMailDesc::new(
            7,
            PriorityLane::High,
            true,
            PayloadFormat::ArrowIpc,
            span,
            99,
        );
        let bytes = desc.to_bytes();
        let reparsed = BoelenMailDesc::from_bytes(&bytes);
        assert_eq!(desc, reparsed);
        assert_eq!(reparsed.fn_id(), 7);
        assert!(reparsed.is_batch());
        assert_eq!(reparsed.state(), MAIL_STATE_QUEUED);
    }

    #[test]
    fn mailbox_ring_mpsc_and_backpressure() {
        let ring = Arc::new(MailboxRing::new(4));
        for i in 0..4u32 {
            ring.push(BoelenMailDesc::new(
                i,
                PriorityLane::Normal,
                false,
                PayloadFormat::Raw,
                0,
                i as u64,
            ))
            .expect("push");
        }
        assert_eq!(
            ring.push(BoelenMailDesc::new(
                99,
                PriorityLane::Normal,
                false,
                PayloadFormat::Raw,
                0,
                99
            )),
            Err(MailboxError::Full)
        );
        let (idx, d) = ring.claim().expect("claim");
        assert_eq!(d.fn_id(), 0);
        assert_eq!(ring.slot_state(idx), MAIL_STATE_CLAIMED);
        ring.complete_slot(idx, MAIL_STATE_DONE, 128);
        assert_eq!(ring.slot_state(idx), MAIL_STATE_DONE);
    }

    #[test]
    fn mailbox_ring_mpmc_stress_wrap_around() {
        let ring = Arc::new(MailboxRing::new(8));
        let producers = 4usize;
        let consumers = 4usize;
        let per_producer = 1000usize;
        let total = producers * per_producer;

        let consumed = Arc::new(AtomicUsize::new(0));
        let sum_in = Arc::new(AtomicU64::new(0));
        let sum_out = Arc::new(AtomicU64::new(0));

        let mut handles = Vec::new();
        for p in 0..producers {
            let r = ring.clone();
            let s_in = sum_in.clone();
            handles.push(thread::spawn(move || {
                for i in 0..per_producer {
                    let id = (p * per_producer + i) as u32;
                    let desc = BoelenMailDesc::new(
                        id,
                        PriorityLane::Normal,
                        false,
                        PayloadFormat::Raw,
                        0,
                        id as u64,
                    );
                    loop {
                        if r.push(desc).is_ok() {
                            s_in.fetch_add(id as u64, Ordering::Relaxed);
                            break;
                        }
                        thread::yield_now();
                    }
                }
            }));
        }

        for _ in 0..consumers {
            let r = ring.clone();
            let c = consumed.clone();
            let s_out = sum_out.clone();
            handles.push(thread::spawn(move || {
                while c.load(Ordering::Relaxed) < total {
                    match r.claim() {
                        Ok((idx, d)) => {
                            s_out.fetch_add(d.fn_id() as u64, Ordering::Relaxed);
                            r.complete_slot(idx, MAIL_STATE_DONE, 0);
                            c.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(MailboxError::Empty) => thread::yield_now(),
                        Err(MailboxError::Full) => unreachable!(),
                    }
                }
            }));
        }

        for h in handles {
            h.join().expect("thread join");
        }
        assert_eq!(consumed.load(Ordering::Relaxed), total);
        assert_eq!(
            sum_in.load(Ordering::Relaxed),
            sum_out.load(Ordering::Relaxed)
        );
    }
}
