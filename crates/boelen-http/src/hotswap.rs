//! 3-Zone Hot-Swap (`ArcSwap` + Zero-Drop Draining) for `boelen dev` (`F4-02`).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use arc_swap::ArcSwap;

/// Versioned handler generation held inside Zone B.
#[derive(Debug, Clone)]
pub struct RouteGeneration<T> {
    pub version: u64,
    pub handler: T,
}

/// Lock-free atomic slot enabling `< 100 ms` hot-swaps with zero dropped requests.
pub struct HotSwapSlot<T> {
    current: ArcSwap<RouteGeneration<T>>,
    next_version: AtomicU64,
}

impl<T> HotSwapSlot<T> {
    pub fn new(initial: T) -> Self {
        Self {
            current: ArcSwap::from_pointee(RouteGeneration {
                version: 1,
                handler: initial,
            }),
            next_version: AtomicU64::new(2),
        }
    }

    /// Borrow the active generation (existing in-flight requests keep their old `Arc`).
    pub fn load(&self) -> Arc<RouteGeneration<T>> {
        self.current.load_full()
    }

    /// Atomically swap in a new generation (`Zone B`) without disturbing in-flight requests.
    pub fn swap(&self, new_handler: T) -> u64 {
        let ver = self.next_version.fetch_add(1, Ordering::AcqRel);
        self.current.store(Arc::new(RouteGeneration {
            version: ver,
            handler: new_handler,
        }));
        ver
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_swap_zero_drop_draining() {
        let slot = HotSwapSlot::new("v1");
        let in_flight = slot.load();
        assert_eq!(in_flight.version, 1);
        assert_eq!(in_flight.handler, "v1");

        let new_ver = slot.swap("v2");
        assert_eq!(new_ver, 2);
        // Old request finishes on v1 while new requests immediately see v2.
        assert_eq!(in_flight.handler, "v1");
        assert_eq!(slot.load().handler, "v2");
    }
}
