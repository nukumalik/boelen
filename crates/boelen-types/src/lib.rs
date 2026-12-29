//! Boelen type system: boundary typing, inference, Smart Type Lowering,
//! Unified Shape Struct, and Range Analysis (Phase 1).

pub mod dict_shape;
pub mod env;
pub mod infer;
pub mod lowering;
pub mod range;

pub use dict_shape::{DictShape, analyze_dict_shapes};
pub use env::{BoelenType, LocalInfo, StructField, TypeEnv};
pub use infer::{TypedFunction, TypedModule, infer_module};
pub use lowering::{LoweredType, lower_type};
pub use range::{IntRange, LoopRangeInfo, analyze_ranges};
