//! Worker process supervision trait (`WorkerSupervisor`).
//!
//! Phase 0 provides the trait contract and a minimal stub implementation.
//! Full OS process supervision (`pidfd`, `kqueue`, Windows Job Objects) arrives in Phase 3.

use thiserror::Error;

/// Opaque identifier for a supervised `@py` worker process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorkerHandle(pub u64);

/// Observed lifecycle state of a supervised worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerStatus {
    Running,
    Exited(i32),
    Crashed,
    Aborted,
}

/// Errors returned by [`WorkerSupervisor`] operations.
#[derive(Debug, Error)]
pub enum SupervisorError {
    #[error("worker supervision not implemented yet for Phase 0")]
    NotImplemented,
    #[error("worker {0:?} not found")]
    NotFound(WorkerHandle),
    #[error("OS error: {0}")]
    Os(#[from] std::io::Error),
}

/// Cross-platform contract for spawning, polling, and forcefully killing worker processes.
pub trait WorkerSupervisor: Send + Sync {
    /// Check the current status of a supervised worker.
    fn status(&self, handle: WorkerHandle) -> Result<WorkerStatus, SupervisorError>;

    /// Forcefully terminate a supervised worker (`SIGKILL` / `TerminateProcess`).
    fn kill(&self, handle: WorkerHandle) -> Result<(), SupervisorError>;
}

/// Minimal Phase 0 stub supervisor.
#[derive(Debug, Default)]
pub struct StubSupervisor;

impl WorkerSupervisor for StubSupervisor {
    fn status(&self, _handle: WorkerHandle) -> Result<WorkerStatus, SupervisorError> {
        Err(SupervisorError::NotImplemented)
    }

    fn kill(&self, _handle: WorkerHandle) -> Result<(), SupervisorError> {
        Err(SupervisorError::NotImplemented)
    }
}
