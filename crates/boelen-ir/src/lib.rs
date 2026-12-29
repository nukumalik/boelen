//! Boelen IR, lowering from `BoelenAst` + `TypedModule`, deterministic printer,
//! Graph Splitter (`@native` vs `@py`), and Auto Loop-Inversion pass (Phases 1 & 3).

pub mod ir;
pub mod loop_inversion;
pub mod lower;
pub mod printer;
pub mod splitter;

pub use ir::{IrExpr, IrFPart, IrFunction, IrGlobalConst, IrModule, IrStmt, IrStmtKind, IrStruct};
pub use loop_inversion::{BatchPlan, find_batchable_loops};
pub use lower::lower_module;
pub use printer::print_module;
pub use splitter::{ExecutionTier, SplitDecision, split_module};
