//! Boelen core runtime (`libboelen_rt.a` / `boelen_rt.lib`) — Phase 1 & 2 core ABI.

pub mod arena;
pub mod async_rt;
pub mod bigint;
pub mod ffi;
pub mod profiler;
pub mod types;
pub mod value;

pub use arena::{EpochArena, EpochId, PromotedSnapshot};
pub use async_rt::{EpochContext, EpochTaskGroup};
pub use bigint::{checked_add, checked_mul, checked_sub};
pub use profiler::{ObservedCall, TypeProfiler};
pub use types::{
    BoelenBytes, BoelenMap, BoelenOptF64, BoelenOptI64, BoelenResultI64, BoelenStr, BoelenVecI64,
};
pub use value::BoelenVal;
