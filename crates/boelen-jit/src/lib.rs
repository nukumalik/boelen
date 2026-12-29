//! Boelen Dual-Gear in-memory JIT backend with automatic C11 fallback (Phase 4, `F4-01`).
//!
//! Designed with a backend-agnostic `JitModule` contract so a full Cranelift backend
//! (`cranelift-jit` / `cranelift-module`) drops in seamlessly.

pub mod compiler;
pub mod fallback;

pub use compiler::{JitCompiledModule, JitError, compile_in_memory};
pub use fallback::{FallbackReason, needs_c11_fallback};
