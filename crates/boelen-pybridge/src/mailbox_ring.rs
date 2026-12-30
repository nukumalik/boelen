//! Lock-free MPMC `MailboxRing` with adaptive draining & anti-lost-wakeup (ADR-01).
//!
//! Layout inside `ShmRegion`:
//! - Bytes `0..256`: [`MailboxWakeHeader`] (4 cache-padded atomics)
//! - Bytes `256..320`: Ring metadata (`capacity: u64`, `slot_size: u64`, `head: u64`, `tail: u64` padded)
//! - Bytes `320..`: `capacity` slots of `[seq: AtomicU64, len: u32, _pad: u32, payload: slot_payload]`

use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering, fence};

use boelen_platform::{MailboxWakeHeader, ShmError, ShmRegion, WakeNotifier, WorkerState};
use thiserror::Error;

pub const RING_META_OFFSET: usize = MailboxWakeHeader::SIZE; // 256
pub const RING_META_SIZE: usize = 64;
pub const SLOTS_OFFSET: usize = RING_META_OFFSET + RING_META_SIZE; // 320
pub const SLOT_HEADER_SIZE: usize = 16; // 8B seq + 4B len + 4B reserved

#[derive(Debug, Error)]
pub enum MailboxError {
    #[error("shared memory error: {0}")]
    Shm(#[from] ShmError),
    #[error("capacity must be a non-zero power of two, got {0}")]
    InvalidCapacity(usize),
    #[error("slot payload size must be non-zero, got {0}")]
    InvalidSlotSize(usize),
    #[error("payload length {len} exceeds slot capacity {max}")]
    PayloadTooLarge { len: usize, max: usize },
    #[error("mailbox ring is full (backpressure 503)")]
    Full,
    #[error("wake notifier error: {0}")]
    Wake(#[from] std::io::Error),
}

/// Lock-free bounded MPMC ring buffer with adaptive draining over [`ShmRegion`].
pub struct MailboxRing {
    region: ShmRegion,
    capacity: usize,
    mask: usize,
    slot_payload_size: usize,
    slot_stride: usize,
}

unsafe impl Send for MailboxRing {}
unsafe impl Sync for MailboxRing {}

impl MailboxRing {
    /// Required SHM byte size for `capacity` slots of `slot_payload_size` bytes.
    pub fn required_size(capacity: usize, slot_payload_size: usize) -> Result<usize, MailboxError> {
        if capacity == 0 || !capacity.is_power_of_two() {
            return Err(MailboxError::InvalidCapacity(capacity));
        }
        if slot_payload_size == 0 {
            return Err(MailboxError::InvalidSlotSize(slot_payload_size));
        }
        let stride = SLOT_HEADER_SIZE
            .checked_add(slot_payload_size)
            .ok_or(MailboxError::InvalidSlotSize(slot_payload_size))?;
        let total = SLOTS_OFFSET
            .checked_add(
                capacity
                    .checked_mul(stride)
                    .ok_or(MailboxError::InvalidCapacity(capacity))?,
            )
            .ok_or(MailboxError::InvalidCapacity(capacity))?;
        Ok(total)
    }

    /// Create and initialize a new named `MailboxRing` in SHM.
    pub fn create(
        name: &str,
        capacity: usize,
        slot_payload_size: usize,
    ) -> Result<Self, MailboxError> {
        let total = Self::required_size(capacity, slot_payload_size)?;
        let mut region = ShmRegion::create(name, total)?;
        let stride = SLOT_HEADER_SIZE + slot_payload_size;

        // Zero entire region so headers and sequences start clean.
        unsafe {
            ptr::write_bytes(region.as_raw_mut_ptr(), 0, total);
        }

        let header = unsafe { &*(region.as_raw_ptr() as *const MailboxWakeHeader) };
        header.init();

        // Store ring meta (capacity, slot_payload_size, enqueue_pos, dequeue_pos).
        unsafe {
            let meta = region.as_raw_mut_ptr().add(RING_META_OFFSET) as *mut u64;
            meta.add(0).write(capacity as u64);
            meta.add(1).write(slot_payload_size as u64);
            meta.add(2).write(0);
            meta.add(3).write(0);
        }

        // Initialize each slot's sequence number to its index.
        for i in 0..capacity {
            let slot_ptr = unsafe { region.as_raw_mut_ptr().add(SLOTS_OFFSET + i * stride) };
            unsafe {
                let seq = slot_ptr as *const AtomicU64;
                (*seq).store(i as u64, Ordering::Relaxed);
            }
        }
        fence(Ordering::Release);

        Ok(Self {
            region,
            capacity,
            mask: capacity - 1,
            slot_payload_size,
            slot_stride: stride,
        })
    }

    /// Open an existing `MailboxRing` in SHM.
    pub fn open(
        name: &str,
        capacity: usize,
        slot_payload_size: usize,
    ) -> Result<Self, MailboxError> {
        let total = Self::required_size(capacity, slot_payload_size)?;
        let region = ShmRegion::open(name, total)?;
        let stride = SLOT_HEADER_SIZE + slot_payload_size;
        Ok(Self {
            region,
            capacity,
            mask: capacity - 1,
            slot_payload_size,
            slot_stride: stride,
        })
    }

    pub fn name(&self) -> &str {
        self.region.name()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn slot_payload_size(&self) -> usize {
        self.slot_payload_size
    }

    /// Shared reference to the cache-padded [`MailboxWakeHeader`].
    pub fn wake_header(&self) -> &MailboxWakeHeader {
        // SAFETY: offset 0 is page-aligned and initialized to `MailboxWakeHeader::SIZE` (256B).
        unsafe { &*(self.region.as_raw_ptr() as *const MailboxWakeHeader) }
    }

    fn enqueue_pos(&self) -> &AtomicU64 {
        unsafe { &*(self.region.as_raw_ptr().add(RING_META_OFFSET + 16) as *const AtomicU64) }
    }

    fn dequeue_pos(&self) -> &AtomicU64 {
        unsafe { &*(self.region.as_raw_ptr().add(RING_META_OFFSET + 24) as *const AtomicU64) }
    }

    fn slot_ptr(&self, idx: usize) -> *mut u8 {
        unsafe {
            self.region
                .as_raw_ptr()
                .add(SLOTS_OFFSET + (idx & self.mask) * self.slot_stride) as *mut u8
        }
    }

    /// Non-blocking enqueue into the ring buffer, followed by the ADR-01
    /// `Release` + `fence(SeqCst)` + `Acquire` state check to prevent lost wake-ups.
    pub fn push(
        &self,
        payload: &[u8],
        notifier: Option<&dyn WakeNotifier>,
    ) -> Result<(), MailboxError> {
        if payload.len() > self.slot_payload_size {
            return Err(MailboxError::PayloadTooLarge {
                len: payload.len(),
                max: self.slot_payload_size,
            });
        }

        let enq = self.enqueue_pos();
        let mut pos = enq.load(Ordering::Relaxed);
        loop {
            let slot = self.slot_ptr(pos as usize);
            let seq = unsafe { &*(slot as *const AtomicU64) };
            let slot_seq = seq.load(Ordering::Acquire);
            let diff = slot_seq as i64 - pos as i64;
            if diff == 0 {
                if enq
                    .compare_exchange_weak(
                        pos,
                        pos.wrapping_add(1),
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                    )
                    .is_ok()
                {
                    // Write payload length and bytes before publishing slot sequence.
                    unsafe {
                        let len_ptr = slot.add(8) as *mut u32;
                        len_ptr.write(payload.len() as u32);
                        let data_ptr = slot.add(SLOT_HEADER_SIZE);
                        ptr::copy_nonoverlapping(payload.as_ptr(), data_ptr, payload.len());
                    }
                    seq.store(pos.wrapping_add(1), Ordering::Release);
                    break;
                }
            } else if diff < 0 {
                return Err(MailboxError::Full);
            } else {
                pos = enq.load(Ordering::Relaxed);
            }
        }

        // ADR-01 anti-lost-wakeup protocol:
        // 1. Ensure slot visibility before updating prod_seq.
        let header = self.wake_header();
        header.prod_seq.0.fetch_add(1, Ordering::Release);

        // 2. Full StoreLoad barrier so prod_seq write is visible before reading state.
        fence(Ordering::SeqCst);

        let prev = header.state.0.load(Ordering::Acquire);
        if prev == WorkerState::Sleeping as u32 {
            header.wake_gen.0.fetch_add(1, Ordering::Release);
            if header
                .state
                .0
                .compare_exchange(
                    WorkerState::Sleeping as u32,
                    WorkerState::Pending as u32,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
                && let Some(n) = notifier
            {
                n.wake_one(header)?;
            }
        } else if prev == WorkerState::Running as u32 {
            let _ = header.state.0.compare_exchange(
                WorkerState::Running as u32,
                WorkerState::Pending as u32,
                Ordering::AcqRel,
                Ordering::Relaxed,
            );
        }

        Ok(())
    }

    /// Non-blocking dequeue of one message payload if available.
    pub fn try_pop(&self) -> Option<Vec<u8>> {
        let deq = self.dequeue_pos();
        let mut pos = deq.load(Ordering::Relaxed);
        loop {
            let slot = self.slot_ptr(pos as usize);
            let seq = unsafe { &*(slot as *const AtomicU64) };
            let slot_seq = seq.load(Ordering::Acquire);
            let diff = slot_seq as i64 - (pos.wrapping_add(1)) as i64;
            if diff == 0 {
                if deq
                    .compare_exchange_weak(
                        pos,
                        pos.wrapping_add(1),
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                    )
                    .is_ok()
                {
                    let len = unsafe { *(slot.add(8) as *const u32) } as usize;
                    let bounded_len = len.min(self.slot_payload_size);
                    let mut out = vec![0u8; bounded_len];
                    unsafe {
                        ptr::copy_nonoverlapping(
                            slot.add(SLOT_HEADER_SIZE),
                            out.as_mut_ptr(),
                            bounded_len,
                        );
                    }
                    seq.store(pos.wrapping_add(self.capacity as u64), Ordering::Release);
                    self.wake_header()
                        .cons_seq
                        .0
                        .fetch_add(1, Ordering::Release);
                    return Some(out);
                }
            } else if diff < 0 {
                return None;
            } else {
                pos = deq.load(Ordering::Relaxed);
            }
        }
    }

    /// Return `true` when there are no ready slots to pop.
    pub fn is_empty(&self) -> bool {
        let pos = self.dequeue_pos().load(Ordering::Acquire);
        let slot = self.slot_ptr(pos as usize);
        let seq = unsafe { &*(slot as *const AtomicU64) };
        let diff = seq.load(Ordering::Acquire) as i64 - pos.wrapping_add(1) as i64;
        diff < 0
    }

    /// Transition worker state to `Running`.
    pub fn set_state_running(&self) {
        self.wake_header()
            .state
            .0
            .store(WorkerState::Running as u32, Ordering::Release);
    }

    /// Load worker state with `Acquire` ordering.
    pub fn load_state_acquire(&self) -> u32 {
        self.wake_header().state.0.load(Ordering::Acquire)
    }

    /// Attempt to park worker back to `Sleeping`, returning `true` if transitioned.
    /// Followed by a `SeqCst` fence so the caller can double-check `is_empty()` safely.
    pub fn try_transition_to_sleeping(&self) -> bool {
        let ok = self
            .wake_header()
            .state
            .0
            .compare_exchange(
                WorkerState::Running as u32,
                WorkerState::Sleeping as u32,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok();
        if ok {
            fence(Ordering::SeqCst);
        }
        ok
    }

    /// Reset worker state to `Sleeping` (used by `WorkerSupervisor` on worker crash).
    pub fn reset_state_sleeping(&self) {
        self.wake_header()
            .state
            .0
            .store(WorkerState::Sleeping as u32, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_platform::create_platform_notifier;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::thread;

    #[test]
    fn mailbox_ring_backpressure_when_full() {
        let name = format!("boelen_ring_full_{}", std::process::id());
        let ring = MailboxRing::create(&name, 4, 64).expect("create ring");
        for i in 0..4u8 {
            ring.push(&[i], None).expect("push");
        }
        assert!(matches!(ring.push(&[9], None), Err(MailboxError::Full)));
        assert_eq!(ring.try_pop(), Some(vec![0]));
        ring.push(&[9], None).expect("push after pop");
    }

    #[test]
    fn mailbox_ring_mpmc_100k_no_lost_wakeup() {
        let name = format!("boelen_ring_mpmc_{}", std::process::id());
        let ring = Arc::new(MailboxRing::create(&name, 1024, 16).expect("create ring"));
        let notifier = Arc::new(create_platform_notifier(&name).expect("create notifier"));

        let producers = 4usize;
        let per_producer = 25_000usize;
        let total = producers * per_producer;
        let consumed = Arc::new(AtomicUsize::new(0));
        let done_producers = Arc::new(AtomicUsize::new(0));

        let c_ring = Arc::clone(&ring);
        let c_notifier = Arc::clone(&notifier);
        let c_consumed = Arc::clone(&consumed);
        let c_done = Arc::clone(&done_producers);

        let consumer = thread::spawn(move || {
            loop {
                c_ring.set_state_running();
                while c_ring.try_pop().is_some() {
                    c_consumed.fetch_add(1, Ordering::Relaxed);
                }
                if c_consumed.load(Ordering::Acquire) >= total {
                    break;
                }
                if c_ring.load_state_acquire() == WorkerState::Pending as u32 {
                    continue;
                }
                if c_ring.try_transition_to_sleeping() {
                    if !c_ring.is_empty() {
                        c_ring.set_state_running();
                        continue;
                    }
                    if c_done.load(Ordering::Acquire) == producers && c_ring.is_empty() {
                        break;
                    }
                    let wake_gen = c_ring.wake_header().wake_gen.0.load(Ordering::Acquire);
                    let _ = c_notifier.wait(
                        c_ring.wake_header(),
                        wake_gen,
                        std::time::Duration::from_millis(5),
                    );
                }
            }
        });

        let mut handles = Vec::new();
        for p in 0..producers {
            let p_ring = Arc::clone(&ring);
            let p_notifier = Arc::clone(&notifier);
            let p_done = Arc::clone(&done_producers);
            handles.push(thread::spawn(move || {
                for i in 0..per_producer {
                    let msg = ((p * per_producer + i) as u64).to_le_bytes();
                    while matches!(
                        p_ring.push(&msg, Some(&*p_notifier)),
                        Err(MailboxError::Full)
                    ) {
                        thread::yield_now();
                    }
                }
                p_done.fetch_add(1, Ordering::Release);
            }));
        }

        for h in handles {
            h.join().unwrap();
        }
        consumer.join().unwrap();

        assert_eq!(consumed.load(Ordering::SeqCst), total);
    }
}
