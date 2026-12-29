//! Automatic Graph Splitter (`@native` vs `@py`) and Tier 1/2/3 classification (`F3-04`).

use std::collections::BTreeMap;

use crate::ir::{IrExpr, IrModule, IrStmt, IrStmtKind};

const PY_PACKAGES: &[&str] = &[
    "pandas",
    "scipy",
    "numpy",
    "torch",
    "django",
    "transformers",
    "sklearn",
    "inspect",
];

const TIER3_BUILTINS: &[&str] = &["eval", "exec", "compile"];

/// Graduated execution tier assigned by the Graph Splitter (spec §10.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionTier {
    /// Tier 1: full `@native` AOT compilation.
    Tier1Native,
    /// Tier 2: auto-fallback to isolated `@py` sidecar.
    Tier2Py,
    /// Tier 3: rejected/quarantined dynamic code execution.
    Tier3Rejected,
}

/// Partitioning decision for a single function symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitDecision {
    pub function: String,
    pub tier: ExecutionTier,
    pub reason: Option<String>,
}

/// Classify every function in `module` into Tier 1 (`@native`), Tier 2 (`@py`), or Tier 3.
pub fn split_module(module: &IrModule) -> BTreeMap<String, SplitDecision> {
    let mut decisions = BTreeMap::new();
    for f in &module.functions {
        if f.is_py {
            decisions.insert(
                f.name.clone(),
                SplitDecision {
                    function: f.name.clone(),
                    tier: ExecutionTier::Tier2Py,
                    reason: Some("decorator:@py".to_string()),
                },
            );
            continue;
        }
        if let Some(reason) = scan_stmts(&f.body) {
            let tier = if reason.starts_with("tier3:") {
                ExecutionTier::Tier3Rejected
            } else {
                ExecutionTier::Tier2Py
            };
            decisions.insert(
                f.name.clone(),
                SplitDecision {
                    function: f.name.clone(),
                    tier,
                    reason: Some(reason),
                },
            );
        } else {
            decisions.insert(
                f.name.clone(),
                SplitDecision {
                    function: f.name.clone(),
                    tier: ExecutionTier::Tier1Native,
                    reason: None,
                },
            );
        }
    }
    decisions
}

fn scan_stmts(stmts: &[IrStmt]) -> Option<String> {
    for stmt in stmts {
        match &stmt.kind {
            IrStmtKind::Expr(e) | IrStmtKind::Assign { value: e, .. } => {
                if let Some(r) = scan_expr(e) {
                    return Some(r);
                }
            }
            IrStmtKind::Return(Some(e)) => {
                if let Some(r) = scan_expr(e) {
                    return Some(r);
                }
            }
            IrStmtKind::If { body, orelse, .. } => {
                if let Some(r) = scan_stmts(body).or_else(|| scan_stmts(orelse)) {
                    return Some(r);
                }
            }
            IrStmtKind::ForRange { body, .. }
            | IrStmtKind::ForEach { body, .. }
            | IrStmtKind::While { body, .. }
            | IrStmtKind::With { body, .. } => {
                if let Some(r) = scan_stmts(body) {
                    return Some(r);
                }
            }
            _ => {}
        }
    }
    None
}

fn scan_expr(expr: &IrExpr) -> Option<String> {
    match expr {
        IrExpr::Call { func, args } => {
            if TIER3_BUILTINS.contains(&func.as_str()) {
                return Some(format!("tier3:{func}"));
            }
            if PY_PACKAGES.contains(&func.as_str()) {
                return Some(format!("pypi:{func}"));
            }
            for a in args {
                if let Some(r) = scan_expr(a) {
                    return Some(r);
                }
            }
            None
        }
        IrExpr::MethodCall { object, args, .. } => {
            if let IrExpr::Var(name) = object.as_ref()
                && PY_PACKAGES.contains(&name.as_str())
            {
                return Some(format!("pypi:{name}"));
            }
            for a in args {
                if let Some(r) = scan_expr(a) {
                    return Some(r);
                }
            }
            None
        }
        IrExpr::BinOp { left, right, .. } => scan_expr(left).or_else(|| scan_expr(right)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower_module;
    use boelen_frontend::parse_module;
    use boelen_types::infer_module;

    #[test]
    fn splitter() {
        let src = r#"
def fast_math(x: int) -> int:
    return x * 2

def ml_job(df: int) -> int:
    return pandas.DataFrame(df)

def unsafe_fn() -> int:
    return eval("1+1")
"#;
        let ast = parse_module(src, "split.py").expect("parse");
        let typed = infer_module(&ast);
        let ir = lower_module(&ast, &typed);
        let decisions = split_module(&ir);

        assert_eq!(decisions["fast_math"].tier, ExecutionTier::Tier1Native);
        assert_eq!(decisions["ml_job"].tier, ExecutionTier::Tier2Py);
        assert_eq!(decisions["ml_job"].reason.as_deref(), Some("pypi:pandas"));
        assert_eq!(decisions["unsafe_fn"].tier, ExecutionTier::Tier3Rejected);
    }
}
