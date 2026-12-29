//! Boelen C11 codegen emitter, `.bsmap` source maps & toolchain driver (Phase 1).

pub mod bsmap;
pub mod emitter;
pub mod toolchain;

pub use bsmap::{SourceMap, SourceMapEntry};
pub use emitter::{EmitOutput, emit_c};
pub use toolchain::{
    CCompiler, CCompilerKind, ToolchainError, compile_c_to_binary, detect_compiler,
};
