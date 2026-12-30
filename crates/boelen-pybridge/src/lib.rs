//! Boelen `@py` sidecar bridge: supervisor, warm spare pool, circuit breaker,
//! zero-copy Arrow/DLPack SHM, unified traceback mapping, and Capability Lock enforcement (Phases 3 & 4).

pub mod advise;
pub mod advise_pipeline;
pub mod breaker;
pub mod edge_meta;
pub mod error_map;
pub mod mailbox_ring;
pub mod pool;
pub mod sandbox_apply;
pub mod shm_ipc;
pub mod supervisor;

pub use advise::{
    MIN_SAMPLES_FOR_ADVICE, RouteAdvice, RouteClass, RouteTimingSample, SamplingConfig,
    TelemetryDump, analyze_samples,
};
pub use advise_pipeline::{
    CandidateSourceInfo, MigrationDecision, MigrationStatus, RuntimeTypeObservation,
    evaluate_candidate, run_advise_pipeline,
};
pub use breaker::{BreakerState, CircuitBreaker};
pub use edge_meta::{
    EdgeExtensionPayload, EdgeJwtClaims, EdgeJwtExtension, EdgeRequestMeta, JwtEdgeStatus,
    decode_arena_str, encode_jwt_claims_arena,
};
pub use error_map::stitch_unified_traceback;
pub use mailbox_ring::{MailboxError, MailboxRing};
pub use pool::WarmSparePool;
pub use sandbox_apply::{config_from_capability, enforce_capability};
pub use shm_ipc::{ARROW_FRAME_MAGIC, ArrowShmFrame, ShmIpcChannel, ShmIpcError};
pub use supervisor::{CrashReport, ManagedWorker, WorkerSupervisorPool};
