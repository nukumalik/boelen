//! Boelen `@py` sidecar bridge: supervisor, warm spare pool, circuit breaker,
//! zero-copy Arrow/DLPack SHM, and unified traceback mapping (Phase 3).

pub mod breaker;
pub mod error_map;
pub mod pool;
pub mod shm_ipc;
pub mod supervisor;

pub use breaker::{BreakerState, CircuitBreaker};
pub use error_map::stitch_unified_traceback;
pub use pool::WarmSparePool;
pub use shm_ipc::{ARROW_FRAME_MAGIC, ArrowShmFrame, ShmIpcChannel, ShmIpcError};
pub use supervisor::{CrashReport, ManagedWorker, WorkerSupervisorPool};
