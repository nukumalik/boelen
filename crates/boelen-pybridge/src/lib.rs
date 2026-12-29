//! Boelen `@py` sidecar bridge: supervisor, warm spare pool, circuit breaker,
//! zero-copy Arrow/DLPack SHM, unified traceback mapping, and Capability Lock enforcement (Phases 3 & 4).

pub mod breaker;
pub mod error_map;
pub mod pool;
pub mod sandbox_apply;
pub mod shm_ipc;
pub mod supervisor;

pub use breaker::{BreakerState, CircuitBreaker};
pub use error_map::stitch_unified_traceback;
pub use pool::WarmSparePool;
pub use sandbox_apply::{config_from_capability, enforce_capability};
pub use shm_ipc::{ARROW_FRAME_MAGIC, ArrowShmFrame, ShmIpcChannel, ShmIpcError};
pub use supervisor::{CrashReport, ManagedWorker, WorkerSupervisorPool};
