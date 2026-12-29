//! Boelen core runtime (`libboelen_rt.a` / `boelen_rt.lib`) — Phases 1–4 core ABI.

pub mod arena;
pub mod async_rt;
pub mod bigint;
pub mod ffi;
pub mod mailbox;
pub mod profiler;
pub mod replay;
pub mod traceback;
pub mod types;
pub mod value;

pub use arena::{EpochArena, EpochId, PromotedSnapshot};
pub use async_rt::{EpochContext, EpochTaskGroup};
pub use bigint::{checked_add, checked_mul, checked_sub};
pub use mailbox::{
    BoelenMailDesc, MAIL_STATE_ABORTED, MAIL_STATE_CLAIMED, MAIL_STATE_CRASHED, MAIL_STATE_DONE,
    MAIL_STATE_EMPTY, MAIL_STATE_QUEUED, MailboxError, MailboxRing, PayloadFormat, PriorityLane,
    pack_trace_span, unpack_trace_span,
};
pub use profiler::{ObservedCall, TypeProfiler};
pub use replay::CrashSnapshot;
pub use traceback::{PyFrame, UnifiedTraceback};
pub use types::{
    BoelenBytes, BoelenMap, BoelenOptF64, BoelenOptI64, BoelenResultI64, BoelenStr, BoelenVecI64,
};
pub use value::BoelenVal;
