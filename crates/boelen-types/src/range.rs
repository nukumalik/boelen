//! Basic Range Analysis for `int` loops (`F1-05`).
//!
//! Marks `for i in range(start, stop)` loops as `overflow_check = false` when bounds
//! are provably safe within `i64`.

use std::collections::BTreeMap;

use boelen_frontend::{Expr, ExprKind, FunctionDef, Stmt, StmtKind};

/// Closed integer interval `[min, max]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntRange {
    pub min: i64,
    pub max: i64,
}

impl IntRange {
    pub fn is_safe_for_inc(self) -> bool {
        self.max < i64::MAX
    }
}

/// Range analysis result for a single loop variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopRangeInfo {
    pub var: String,
    pub range: IntRange,
    pub overflow_check: bool,
}

/// Analyze `for ... in range(...)` loops inside `func`.
pub fn analyze_ranges(func: &FunctionDef) -> BTreeMap<String, LoopRangeInfo> {
    let mut out = BTreeMap::new();
    walk_stmts(&func.body, &mut out);
    out
}

fn eval_const_int(expr: &Expr) -> Option<i64> {
    match &expr.kind {
        ExprKind::Int(v) => Some(*v),
        ExprKind::UnaryOp {
            op: boelen_frontend::UnaryOp::Neg,
            operand,
        } => eval_const_int(operand).and_then(|v| v.checked_neg()),
        _ => None,
    }
}

fn walk_stmts(stmts: &[Stmt], out: &mut BTreeMap<String, LoopRangeInfo>) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::For { target, iter, body } => {
                if let ExprKind::Call { func, args, .. } = &iter.kind
                    && let ExprKind::Name(name) = &func.kind
                    && name == "range"
                {
                    let (start, stop, step) = match args.as_slice() {
                        [only] => (Some(0), eval_const_int(only), Some(1)),
                        [a, b] => (eval_const_int(a), eval_const_int(b), Some(1)),
                        [a, b, s] => (eval_const_int(a), eval_const_int(b), eval_const_int(s)),
                        _ => (None, None, None),
                    };
                    if let (Some(lo), Some(hi), Some(st)) = (start, stop, step)
                        && st != 0
                    {
                        if st > 0 && hi > lo {
                            let r = IntRange {
                                min: lo,
                                max: hi.saturating_sub(1),
                            };
                            out.insert(
                                target.clone(),
                                LoopRangeInfo {
                                    var: target.clone(),
                                    range: r,
                                    overflow_check: !r.is_safe_for_inc(),
                                },
                            );
                        } else if st < 0 && lo > hi {
                            let r = IntRange {
                                min: hi.saturating_add(1),
                                max: lo,
                            };
                            out.insert(
                                target.clone(),
                                LoopRangeInfo {
                                    var: target.clone(),
                                    range: r,
                                    overflow_check: lo < i64::MAX && hi > i64::MIN,
                                },
                            );
                        }
                    } else if start == Some(0) && args.len() <= 2 {
                        // Runtime upper bound `n` is not statically proven <= i64::MAX;
                        // keep overflow_check enabled for soundness.
                        out.insert(
                            target.clone(),
                            LoopRangeInfo {
                                var: target.clone(),
                                range: IntRange {
                                    min: 0,
                                    max: i64::MAX,
                                },
                                overflow_check: true,
                            },
                        );
                    }
                }
                walk_stmts(body, out);
            }
            StmtKind::If { body, orelse, .. } => {
                walk_stmts(body, out);
                walk_stmts(orelse, out);
            }
            StmtKind::While { body, .. } => walk_stmts(body, out),
            StmtKind::Try {
                body,
                handlers,
                finalbody,
            } => {
                walk_stmts(body, out);
                for h in handlers {
                    walk_stmts(&h.body, out);
                }
                walk_stmts(finalbody, out);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_frontend::{StmtKind, parse_module};

    #[test]
    fn elides_overflow_check_on_safe_range_loop() {
        let ast = parse_module(
            r#"
def sum_n(n: int) -> int:
    total = 0
    for i in range(0, 100):
        total = total + i
    for j in range(0, n):
        total = total + j
    return total
"#,
            "range.py",
        )
        .expect("parse");
        let StmtKind::FunctionDef(f) = &ast.body[0].kind else {
            panic!("expected fn");
        };
        let ranges = analyze_ranges(f);
        assert!(!ranges["i"].overflow_check);
        assert_eq!(ranges["i"].range, IntRange { min: 0, max: 99 });
        assert!(ranges["j"].overflow_check);
    }
}
