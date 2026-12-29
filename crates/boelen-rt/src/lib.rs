//! Boelen core runtime (`libboelen_rt.a` / `boelen_rt.lib`) — Phase 1 core ABI.

pub mod bigint;
pub mod ffi;
pub mod types;

pub use bigint::{checked_add, checked_mul, checked_sub};
pub use types::{
    BoelenBytes, BoelenMap, BoelenOptF64, BoelenOptI64, BoelenResultI64, BoelenStr, BoelenVecI64,
};
