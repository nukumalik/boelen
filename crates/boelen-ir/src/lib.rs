//! Boelen IR, lowering from `BoelenAst` + `TypedModule`, and deterministic printer (Phase 1).

pub mod ir;
pub mod lower;
pub mod printer;

pub use ir::{IrExpr, IrFPart, IrFunction, IrGlobalConst, IrModule, IrStmt, IrStmtKind, IrStruct};
pub use lower::lower_module;
pub use printer::print_module;
