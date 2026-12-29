//! Auto-fallback detection for IR features not yet supported by in-memory JIT (`F4-01`).

use boelen_frontend::BinOp;
use boelen_ir::{IrExpr, IrFunction, IrStmt, IrStmtKind};

/// Reason a function falls back from in-memory JIT to incremental C11 compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FallbackReason {
    IsPyZone,
    UnsupportedStmt(&'static str),
    UnsupportedExpr(&'static str),
}

/// Inspect an [`IrFunction`] and strictly reject any IR construct not faithfully
/// implemented by [`crate::JitCompiledModule::eval_f64`].
pub fn needs_c11_fallback(func: &IrFunction) -> Option<FallbackReason> {
    if func.is_py {
        return Some(FallbackReason::IsPyZone);
    }
    scan_stmts(&func.body)
}

fn scan_stmts(stmts: &[IrStmt]) -> Option<FallbackReason> {
    for s in stmts {
        match &s.kind {
            IrStmtKind::Assign { value, .. } => {
                if let Some(r) = scan_expr(value) {
                    return Some(r);
                }
            }
            IrStmtKind::Return(Some(v)) => {
                if let Some(r) = scan_expr(v) {
                    return Some(r);
                }
            }
            IrStmtKind::Return(None) | IrStmtKind::Pass => {}
            IrStmtKind::Try { .. } => return Some(FallbackReason::UnsupportedStmt("try/except")),
            IrStmtKind::With { .. } => return Some(FallbackReason::UnsupportedStmt("with")),
            IrStmtKind::If { .. } => return Some(FallbackReason::UnsupportedStmt("if")),
            IrStmtKind::ForRange { .. } => {
                return Some(FallbackReason::UnsupportedStmt("for-range"));
            }
            IrStmtKind::ForEach { .. } => return Some(FallbackReason::UnsupportedStmt("for-each")),
            IrStmtKind::While { .. } => return Some(FallbackReason::UnsupportedStmt("while")),
            IrStmtKind::Match { .. } => return Some(FallbackReason::UnsupportedStmt("match")),
            IrStmtKind::AugAssign { .. } => {
                return Some(FallbackReason::UnsupportedStmt("aug-assign"));
            }
            IrStmtKind::SetField { .. } => {
                return Some(FallbackReason::UnsupportedStmt("set-field"));
            }
            IrStmtKind::SetIndex { .. } => {
                return Some(FallbackReason::UnsupportedStmt("set-index"));
            }
            IrStmtKind::Expr(_) => return Some(FallbackReason::UnsupportedStmt("expr-stmt")),
            IrStmtKind::Raise(_) => return Some(FallbackReason::UnsupportedStmt("raise")),
            IrStmtKind::Break => return Some(FallbackReason::UnsupportedStmt("break")),
            IrStmtKind::Continue => return Some(FallbackReason::UnsupportedStmt("continue")),
        }
    }
    None
}

fn scan_expr(expr: &IrExpr) -> Option<FallbackReason> {
    match expr {
        IrExpr::Int(_) | IrExpr::Float(_) | IrExpr::Var(_) => None,
        IrExpr::BinOp { left, op, right } => {
            if !matches!(
                op,
                BinOp::Add
                    | BinOp::Sub
                    | BinOp::Mul
                    | BinOp::Div
                    | BinOp::FloorDiv
                    | BinOp::Mod
                    | BinOp::Pow
            ) {
                return Some(FallbackReason::UnsupportedExpr("bitwise-op"));
            }
            scan_expr(left).or_else(|| scan_expr(right))
        }
        IrExpr::Bool(_) => Some(FallbackReason::UnsupportedExpr("bool")),
        IrExpr::Str(_) => Some(FallbackReason::UnsupportedExpr("str")),
        IrExpr::None => Some(FallbackReason::UnsupportedExpr("none")),
        IrExpr::UnaryOp { .. } => Some(FallbackReason::UnsupportedExpr("unary-op")),
        IrExpr::BoolOp { .. } => Some(FallbackReason::UnsupportedExpr("bool-op")),
        IrExpr::Compare { .. } => Some(FallbackReason::UnsupportedExpr("compare")),
        IrExpr::Call { .. } => Some(FallbackReason::UnsupportedExpr("call")),
        IrExpr::MethodCall { .. } => Some(FallbackReason::UnsupportedExpr("method-call")),
        IrExpr::Field { .. } => Some(FallbackReason::UnsupportedExpr("field")),
        IrExpr::Index { .. } => Some(FallbackReason::UnsupportedExpr("index")),
        IrExpr::List(_) => Some(FallbackReason::UnsupportedExpr("list")),
        IrExpr::Dict(_) => Some(FallbackReason::UnsupportedExpr("dict")),
        IrExpr::FString(_) => Some(FallbackReason::UnsupportedExpr("fstring")),
        IrExpr::IfExp { .. } => Some(FallbackReason::UnsupportedExpr("ifexp")),
    }
}
