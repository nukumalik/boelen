//! Colorless async runtime bound to [`EpochId`] with structured cancellation (`F2-03`).

use std::future::Future;
use std::sync::{Arc, Mutex};

use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::arena::{EpochArena, EpochId};

/// Shared cancellation token and arena bound to one request/event epoch.
#[derive(Clone)]
pub struct EpochContext {
    epoch_id: EpochId,
    cancel_tx: Arc<watch::Sender<bool>>,
    cancel_rx: watch::Receiver<bool>,
    arena: Arc<Mutex<EpochArena>>,
}

impl EpochContext {
    /// Start a new epoch with its own [`EpochArena`].
    pub fn new(arena_capacity: usize) -> Self {
        let arena = EpochArena::new(arena_capacity);
        let epoch_id = arena.epoch_id();
        let (tx, rx) = watch::channel(false);
        Self {
            epoch_id,
            cancel_tx: Arc::new(tx),
            cancel_rx: rx,
            arena: Arc::new(Mutex::new(arena)),
        }
    }

    pub fn epoch_id(&self) -> EpochId {
        self.epoch_id
    }

    pub fn is_cancelled(&self) -> bool {
        *self.cancel_rx.borrow()
    }

    pub fn subscribe_cancel(&self) -> watch::Receiver<bool> {
        self.cancel_rx.clone()
    }

    pub fn cancel(&self) {
        let _ = self.cancel_tx.send(true);
    }

    pub fn arena(&self) -> &Arc<Mutex<EpochArena>> {
        &self.arena
    }

    /// Create a structured task group bound to this epoch.
    pub fn task_group(&self) -> EpochTaskGroup {
        EpochTaskGroup {
            ctx: self.clone(),
            handles: Vec::new(),
        }
    }
}

/// Group of child Tokio tasks bound to a parent [`EpochContext`].
///
/// Cancelling the parent epoch aborts all child tasks and resets the arena safely.
pub struct EpochTaskGroup {
    ctx: EpochContext,
    handles: Vec<JoinHandle<()>>,
}

impl EpochTaskGroup {
    /// Spawn a cooperative task that automatically terminates if the epoch is cancelled.
    pub fn spawn<F>(&mut self, fut: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let mut rx = self.ctx.subscribe_cancel();
        let handle = tokio::spawn(async move {
            if *rx.borrow_and_update() {
                return;
            }
            tokio::select! {
                _ = fut => {}
                _ = rx.changed() => {}
            }
        });
        self.handles.push(handle);
    }

    /// Cancel the parent epoch, await all child task shutdowns, and reset the arena.
    pub async fn cancel_and_reset(mut self) {
        self.ctx.cancel();
        for h in self.handles.drain(..) {
            h.abort();
            let _ = h.await;
        }
        if let Ok(mut arena) = self.ctx.arena.lock() {
            arena.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[tokio::test]
    async fn cancel_epoch_aborts_children_and_resets_arena() {
        let ctx = EpochContext::new(1024);
        {
            let mut arena = ctx.arena().lock().unwrap();
            let _ = arena.alloc_bytes(b"request-scoped");
            assert!(arena.used() > 0);
        }

        let completed = Arc::new(AtomicBool::new(false));
        let flag = completed.clone();
        let mut group = ctx.task_group();
        group.spawn(async move {
            tokio::time::sleep(Duration::from_secs(30)).await;
            flag.store(true, Ordering::Relaxed);
        });

        group.cancel_and_reset().await;
        assert!(ctx.is_cancelled());
        assert!(!completed.load(Ordering::Relaxed));
        let arena = ctx.arena().lock().unwrap();
        assert_eq!(arena.used(), 0);
        assert_eq!(arena.live_allocs(), 0);
    }
}
