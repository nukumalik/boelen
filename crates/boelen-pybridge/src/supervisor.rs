//! Crash-resilient `@py` worker supervisor with warm spare rotation (`F3-02`).

use std::process::{Child, Command, Stdio};
use std::time::Instant;

use boelen_rt::{MAIL_STATE_CRASHED, MailboxRing};

use crate::breaker::{BreakerState, CircuitBreaker};
use crate::pool::{PoolWorker, WarmSparePool};

/// Managed subprocess worker handle.
pub struct ManagedWorker {
    pub slot: PoolWorker,
    child: Option<Child>,
}

impl ManagedWorker {
    pub fn spawn_python_sleep(slot: PoolWorker, python_bin: &str) -> std::io::Result<Self> {
        let child = Command::new(python_bin)
            .args(["-c", "import time; time.sleep(60)"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self {
            slot: PoolWorker {
                id: slot.id,
                pid: Some(child.id()),
            },
            child: Some(child),
        })
    }

    pub fn kill_and_reap(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ManagedWorker {
    fn drop(&mut self) {
        self.kill_and_reap();
    }
}

/// Structured report emitted when a worker crashes mid-flight.
#[derive(Debug, Clone)]
pub struct CrashReport {
    pub slot_idx: usize,
    pub old_worker_id: u64,
    pub replacement_worker_id: u64,
    pub recovery_us: u128,
    pub breaker_state: BreakerState,
}

/// Coordinates mailbox slot reclamation, warm spare promotion, and circuit breaking.
pub struct WorkerSupervisorPool {
    pool: WarmSparePool,
    breaker: CircuitBreaker,
}

impl WorkerSupervisorPool {
    pub fn new(warm_spares: usize, crash_threshold: u32) -> Self {
        Self {
            pool: WarmSparePool::new(warm_spares),
            breaker: CircuitBreaker::new(crash_threshold),
        }
    }

    pub fn breaker(&self) -> &CircuitBreaker {
        &self.breaker
    }

    /// Reclaim a `CLAIMED` mailbox slot after a worker crash and promote a warm spare.
    pub fn handle_crash(
        &mut self,
        ring: &MailboxRing,
        slot_idx: usize,
        crashed_worker: &mut ManagedWorker,
    ) -> CrashReport {
        let start = Instant::now();
        crashed_worker.kill_and_reap();
        ring.complete_slot(slot_idx, MAIL_STATE_CRASHED, 0xDEAD);
        self.breaker.record_crash();
        let replacement = self.pool.acquire_or_spawn();
        let recovery_us = start.elapsed().as_micros();
        CrashReport {
            slot_idx,
            old_worker_id: crashed_worker.slot.id,
            replacement_worker_id: replacement.id,
            recovery_us,
            breaker_state: self.breaker.state(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_rt::{BoelenMailDesc, MAIL_STATE_CLAIMED, PayloadFormat, PriorityLane};

    fn python_bin() -> &'static str {
        for bin in ["python3", "python"] {
            if let Ok(s) = Command::new(bin)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                && s.success()
            {
                return bin;
            }
        }
        panic!("python not found");
    }

    #[test]
    fn crash_recovery() {
        let py = python_bin();
        let ring = MailboxRing::new(8);
        let mut sup = WorkerSupervisorPool::new(2, 3);

        for attempt in 1..=3 {
            let idx = ring
                .push(BoelenMailDesc::new(
                    1,
                    PriorityLane::Normal,
                    false,
                    PayloadFormat::Raw,
                    0,
                    attempt as u64,
                ))
                .expect("push");
            let (claimed_idx, _) = ring.claim().expect("claim");
            assert_eq!(claimed_idx, idx);
            assert_eq!(ring.slot_state(claimed_idx), MAIL_STATE_CLAIMED);

            let mut worker =
                ManagedWorker::spawn_python_sleep(sup.pool.acquire_or_spawn(), py).expect("spawn");
            let report = sup.handle_crash(&ring, claimed_idx, &mut worker);

            assert_eq!(ring.slot_state(claimed_idx), MAIL_STATE_CRASHED);
            assert_ne!(report.old_worker_id, report.replacement_worker_id);
            assert!(
                report.recovery_us < 50_000,
                "recovery took {} us (>= 50 ms)",
                report.recovery_us
            );
            if attempt < 3 {
                assert_eq!(report.breaker_state, BreakerState::Closed);
            } else {
                assert_eq!(report.breaker_state, BreakerState::Open);
            }
        }
    }
}
