//! Boelen C11 codegen emitter, `.bsmap` source maps & toolchain driver (Phase 1).

pub mod bsmap;
pub mod cabi;
pub mod emitter;
pub mod toolchain;

pub use bsmap::{SourceMap, SourceMapEntry};
pub use cabi::{CAbiExportSpec, emit_shared_lib_header, fn_source_hash};
pub use emitter::{EmitOutput, emit_c};
pub use toolchain::{
    CCompiler, CCompilerKind, ToolchainError, compile_c_to_binary, compile_c_to_shared_lib,
    detect_compiler, shared_lib_extension,
};
