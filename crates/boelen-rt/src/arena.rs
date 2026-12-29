//! Epoch-Scoped Region Memory (`EpochArena`) — O(1) bump allocator + 1-step reset (`F2-01`).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_EPOCH_ID: AtomicU64 = AtomicU64::new(1);

/// Unique identifier for a request/event epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EpochId(pub u64);

impl EpochId {
    pub fn next() -> Self {
        Self(NEXT_EPOCH_ID.fetch_add(1, Ordering::Relaxed))
    }
}

/// Immutable snapshot created when a value escapes an [`EpochArena`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotedSnapshot(pub Arc<[u8]>);

/// Linear bump arena bound to a single [`EpochId`].
///
/// Allocations advance an integer cursor (`O(1)`), and [`EpochArena::reset`]
/// reclaims the entire region in one step without freeing the backing buffer.
#[derive(Debug)]
pub struct EpochArena {
    epoch_id: EpochId,
    buf: Vec<u8>,
    cursor: usize,
    live_allocs: usize,
    total_allocs: u64,
    total_resets: u64,
}

impl EpochArena {
    /// Create a new arena with `capacity` pre-allocated bytes.
    pub fn new(capacity: usize) -> Self {
        Self {
            epoch_id: EpochId::next(),
            buf: vec![0u8; capacity.max(64)],
            cursor: 0,
            live_allocs: 0,
            total_allocs: 0,
            total_resets: 0,
        }
    }

    /// Current epoch identifier.
    pub fn epoch_id(&self) -> EpochId {
        self.epoch_id
    }

    /// Bytes currently used in this epoch.
    pub fn used(&self) -> usize {
        self.cursor
    }

    /// Total backing capacity in bytes.
    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    /// Number of allocations made since the last reset.
    pub fn live_allocs(&self) -> usize {
        self.live_allocs
    }

    /// Total number of resets performed.
    pub fn total_resets(&self) -> u64 {
        self.total_resets
    }

    /// Allocate `size` bytes aligned to `align` (power of two). Returns the offset.
    pub fn alloc_offset(&mut self, size: usize, align: usize) -> usize {
        let align = align.max(1).next_power_of_two();
        let aligned = self
            .cursor
            .checked_add(align - 1)
            .expect("arena alignment overflow")
            & !(align - 1);
        let end = aligned.checked_add(size).expect("arena overflow");
        if end > self.buf.len() {
            let doubled = self.buf.len().checked_mul(2).unwrap_or(end);
            let new_cap = doubled.max(end);
            self.buf.resize(new_cap, 0);
        }
        self.cursor = end;
        self.live_allocs += 1;
        self.total_allocs += 1;
        aligned
    }

    /// Copy `bytes` into the arena and return its `(offset, len)` span.
    pub fn alloc_bytes(&mut self, bytes: &[u8]) -> (usize, usize) {
        let off = self.alloc_offset(bytes.len(), 8);
        self.buf[off..off + bytes.len()].copy_from_slice(bytes);
        (off, bytes.len())
    }

    /// Borrow a slice allocated at `(offset, len)`.
    pub fn slice(&self, offset: usize, len: usize) -> &[u8] {
        &self.buf[offset..offset + len]
    }

    /// Auto-promote an escaping slice to an immutable heap snapshot.
    pub fn promote(&self, offset: usize, len: usize) -> PromotedSnapshot {
        PromotedSnapshot(Arc::from(&self.buf[offset..offset + len]))
    }

    /// Reset the arena, zeroing used bytes to prevent cross-epoch data leaks, and advance [`EpochId`].
    pub fn reset(&mut self) {
        if self.cursor > 0 {
            self.buf[..self.cursor].fill(0);
        }
        self.cursor = 0;
        self.live_allocs = 0;
        self.total_resets += 1;
        self.epoch_id = EpochId::next();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stress_100k_cycles_zero_leaks() {
        let mut arena = EpochArena::new(4096);
        let initial_cap = arena.capacity();
        for i in 0u64..100_000 {
            let payload = i.to_le_bytes();
            let (off, len) = arena.alloc_bytes(&payload);
            assert_eq!(arena.slice(off, len), &payload);
            if i == 42 {
                let snap = arena.promote(off, len);
                assert_eq!(&*snap.0, &payload);
            }
            arena.reset();
            assert_eq!(arena.used(), 0);
            assert_eq!(arena.live_allocs(), 0);
        }
        assert_eq!(arena.capacity(), initial_cap);
        assert_eq!(arena.total_resets(), 100_000);
    }
}
