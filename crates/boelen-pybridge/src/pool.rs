//! Warm spare worker pool for `< 50 ms` crash recovery (`F3-02`).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_WORKER_ID: AtomicU64 = AtomicU64::new(1);

/// Lightweight worker slot handle inside the warm spare pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolWorker {
    pub id: u64,
    pub pid: Option<u32>,
}

/// Pool maintaining pre-warmed spare worker slots for instant failover.
pub struct WarmSparePool {
    spares: VecDeque<PoolWorker>,
    target_size: usize,
}

impl WarmSparePool {
    pub fn new(target_size: usize) -> Self {
        let mut spares = VecDeque::with_capacity(target_size);
        for _ in 0..target_size {
            spares.push_back(PoolWorker {
                id: NEXT_WORKER_ID.fetch_add(1, Ordering::Relaxed),
                pid: None,
            });
        }
        Self {
            spares,
            target_size,
        }
    }

    pub fn available(&self) -> usize {
        self.spares.len()
    }

    /// Promote a warm spare into active service and replenish a new slot.
    pub fn acquire_or_spawn(&mut self) -> PoolWorker {
        let worker = self.spares.pop_front().unwrap_or_else(|| PoolWorker {
            id: NEXT_WORKER_ID.fetch_add(1, Ordering::Relaxed),
            pid: None,
        });
        while self.spares.len() < self.target_size {
            self.spares.push_back(PoolWorker {
                id: NEXT_WORKER_ID.fetch_add(1, Ordering::Relaxed),
                pid: None,
            });
        }
        worker
    }
}
