//! Auto Loop-Inversion & Speculative Batching pass (`F3-05`).
//!
//! Compresses loops that call a batchable `@py` function into a single SHM mailbox crossing.

use std::collections::HashSet;

use crate::ir::{IrExpr, IrModule, IrStmt, IrStmtKind};

/// Batch plan emitted when a loop calling a `@py` function is inverted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchPlan {
    pub caller_fn: String,
    pub target_py_fn: String,
    pub loop_var: String,
    pub crossings_before: Option<u64>,
    pub crossings_after: u64,
}

/// Detect loops in `module` that invoke a `@py` function and compress them to 1× crossing.
pub fn find_batchable_loops(module: &IrModule) -> Vec<BatchPlan> {
    let py_fns: HashSet<&str> = module
        .functions
        .iter()
        .filter(|f| f.is_py)
        .map(|f| f.name.as_str())
        .collect();

    let mut plans = Vec::new();
    for f in &module.functions {
        for stmt in &f.body {
            if let IrStmtKind::ForRange {
                var,
                start,
                stop,
                body,
                ..
            } = &stmt.kind
                && let Some(target) = find_py_call(body, &py_fns)
            {
                let count = match (start, stop) {
                    (IrExpr::Int(a), IrExpr::Int(b)) if b > a => {
                        u64::try_from(*b as i128 - *a as i128).ok()
                    }
                    _ => None,
                };
                plans.push(BatchPlan {
                    caller_fn: f.name.clone(),
                    target_py_fn: target,
                    loop_var: var.clone(),
                    crossings_before: count,
                    crossings_after: 1,
                });
            }
        }
    }
    plans
}

fn find_py_call(stmts: &[IrStmt], py_fns: &HashSet<&str>) -> Option<String> {
    for stmt in stmts {
        match &stmt.kind {
            IrStmtKind::Expr(e) | IrStmtKind::Assign { value: e, .. } => {
                if let Some(name) = expr_py_call(e, py_fns) {
                    return Some(name);
                }
            }
            _ => {}
        }
    }
    None
}

fn expr_py_call(expr: &IrExpr, py_fns: &HashSet<&str>) -> Option<String> {
    if let IrExpr::Call { func, .. } = expr
        && py_fns.contains(func.as_str())
    {
        return Some(func.clone());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower_module;
    use boelen_frontend::parse_module;
    use boelen_types::infer_module;

    #[test]
    fn loop_inversion() {
        let src = r#"
@py(deps=["pandas"])
def score_item(x: int) -> int:
    return x

def batch_all() -> int:
    acc = 0
    for i in range(0, 10000):
        acc = score_item(i)
    return acc
"#;
        let ast = parse_module(src, "batch.py").expect("parse");
        let typed = infer_module(&ast);
        let ir = lower_module(&ast, &typed);
        let plans = find_batchable_loops(&ir);

        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].caller_fn, "batch_all");
        assert_eq!(plans[0].target_py_fn, "score_item");
        assert_eq!(plans[0].crossings_before, Some(10_000));
        assert_eq!(plans[0].crossings_after, 1);
    }
}
