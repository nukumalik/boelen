//! Auto-fallback detection for IR features not yet supported by in-memory JIT (`F4-01`).

use boelen_ir::{IrFunction, IrStmt, IrStmtKind};

/// Reason a function falls back from in-memory JIT to incremental C11 compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FallbackReason {
    IsPyZone,
    UnsupportedStmt(&'static str),
}

/// Inspect an [`IrFunction`] and decide whether it must fall back to C11.
pub fn needs_c11_fallback(func: &IrFunction) -> Option<FallbackReason> {
    if func.is_py {
        return Some(FallbackReason::IsPyZone);
    }
    scan_stmts(&func.body)
}

fn scan_stmts(stmts: &[IrStmt]) -> Option<FallbackReason> {
    for s in stmts {
        match &s.kind {
            IrStmtKind::Try { .. } => return Some(FallbackReason::UnsupportedStmt("try/except")),
            IrStmtKind::With { .. } => return Some(FallbackReason::UnsupportedStmt("with")),
            IrStmtKind::If { body, orelse, .. } => {
                if let Some(r) = scan_stmts(body).or_else(|| scan_stmts(orelse)) {
                    return Some(r);
                }
            }
            _ => {}
        }
    }
    None
}
