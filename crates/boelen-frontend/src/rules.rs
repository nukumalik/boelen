//! Static Boelen language rules:
//! - `UPPER_SNAKE_CASE` = deeply immutable `const` (reject reassignment & interior mutation)
//! - Tier 3 rejection: `eval`/`exec`/`compile` inside `@native`

use std::collections::HashSet;

use crate::ast::{BoelenAst, Expr, ExprKind, Stmt, StmtKind};
use crate::diagnostics::Diagnostic;

const MUTATING_METHODS: &[&str] = &[
    "append",
    "extend",
    "insert",
    "pop",
    "remove",
    "clear",
    "reverse",
    "sort",
    "update",
    "setdefault",
];

const TIER3_BUILTINS: &[&str] = &["eval", "exec", "compile"];

/// Returns `true` for `UPPER_SNAKE_CASE` identifiers (excluding `PascalCase` / single lowercase).
pub fn is_upper_snake_case(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let mut has_upper = false;
    for ch in name.chars() {
        if ch.is_ascii_uppercase() {
            has_upper = true;
        } else if ch.is_ascii_lowercase() || !(ch.is_ascii_digit() || ch == '_') {
            return false;
        }
    }
    has_upper
}

/// Validate `UPPER_SNAKE_CASE` immutability and Tier 3 restrictions.
pub fn check_rules(ast: &BoelenAst) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let mut consts = HashSet::new();
    check_stmts(&ast.body, &mut consts, false, &mut diags);
    diags
}

fn check_stmts(
    stmts: &[Stmt],
    consts: &mut HashSet<String>,
    in_py: bool,
    diags: &mut Vec<Diagnostic>,
) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Assign { target, value } => {
                check_expr(value, consts, in_py, diags);
                check_assign_target(target, consts, diags);
            }
            StmtKind::AnnAssign { target, value, .. } => {
                if let Some(v) = value {
                    check_expr(v, consts, in_py, diags);
                }
                check_assign_target(target, consts, diags);
            }
            StmtKind::AugAssign { target, value, .. } => {
                check_expr(value, consts, in_py, diags);
                if let ExprKind::Name(name) = &target.kind
                    && is_upper_snake_case(name)
                {
                    diags.push(
                        Diagnostic::error(
                            "E001",
                            &stmt.span.file,
                            stmt.span.line,
                            stmt.span.col,
                            format!("cannot reassign UPPERCASE const `{name}`"),
                        )
                        .with_hint("use snake_case for mutable variables"),
                    );
                }
            }
            StmtKind::Delete { target } => {
                if let ExprKind::Subscript { value, .. } = &target.kind
                    && let ExprKind::Name(name) = &value.kind
                    && is_upper_snake_case(name)
                {
                    diags.push(
                        Diagnostic::error(
                            "E002",
                            &stmt.span.file,
                            stmt.span.line,
                            stmt.span.col,
                            format!("cannot mutate UPPERCASE const `{name}`"),
                        )
                        .with_hint("UPPERCASE bindings are deeply immutable"),
                    );
                }
            }
            StmtKind::FunctionDef(f) => {
                // Separate local scope so shadowing a module-level const is not flagged as E001.
                let mut fn_consts = HashSet::new();
                check_stmts(&f.body, &mut fn_consts, f.is_py(), diags);
            }
            StmtKind::ClassDef(c) => {
                let mut cls_consts = HashSet::new();
                check_stmts(&c.body, &mut cls_consts, in_py, diags);
            }
            StmtKind::If { test, body, orelse } => {
                check_expr(test, consts, in_py, diags);
                let mut body_consts = consts.clone();
                let mut else_consts = consts.clone();
                check_stmts(body, &mut body_consts, in_py, diags);
                check_stmts(orelse, &mut else_consts, in_py, diags);
            }
            StmtKind::For { iter, body, .. } => {
                check_expr(iter, consts, in_py, diags);
                let mut body_consts = consts.clone();
                check_stmts(body, &mut body_consts, in_py, diags);
            }
            StmtKind::While { test, body } => {
                check_expr(test, consts, in_py, diags);
                let mut body_consts = consts.clone();
                check_stmts(body, &mut body_consts, in_py, diags);
            }
            StmtKind::Match { subject, cases } => {
                check_expr(subject, consts, in_py, diags);
                for c in cases {
                    let mut case_consts = consts.clone();
                    check_stmts(&c.body, &mut case_consts, in_py, diags);
                }
            }
            StmtKind::Try {
                body,
                handlers,
                finalbody,
            } => {
                let mut try_consts = consts.clone();
                check_stmts(body, &mut try_consts, in_py, diags);
                for h in handlers {
                    let mut h_consts = consts.clone();
                    check_stmts(&h.body, &mut h_consts, in_py, diags);
                }
                let mut f_consts = consts.clone();
                check_stmts(finalbody, &mut f_consts, in_py, diags);
            }
            StmtKind::With { items, body } => {
                for item in items {
                    check_expr(&item.context_expr, consts, in_py, diags);
                }
                check_stmts(body, consts, in_py, diags);
            }
            StmtKind::Return { value: Some(v) } | StmtKind::Raise { value: Some(v) } => {
                check_expr(v, consts, in_py, diags);
            }
            StmtKind::Expr(e) => check_expr(e, consts, in_py, diags),
            _ => {}
        }
    }
}

fn check_assign_target(target: &Expr, consts: &mut HashSet<String>, diags: &mut Vec<Diagnostic>) {
    match &target.kind {
        ExprKind::Name(name) if is_upper_snake_case(name) => {
            if !consts.insert(name.clone()) {
                diags.push(
                    Diagnostic::error(
                        "E001",
                        &target.span.file,
                        target.span.line,
                        target.span.col,
                        format!("cannot reassign UPPERCASE const `{name}`"),
                    )
                    .with_hint("use snake_case for mutable variables"),
                );
            }
        }
        ExprKind::Subscript { value, .. } => {
            if let ExprKind::Name(name) = &value.kind
                && is_upper_snake_case(name)
            {
                diags.push(
                    Diagnostic::error(
                        "E002",
                        &target.span.file,
                        target.span.line,
                        target.span.col,
                        format!("cannot mutate UPPERCASE const `{name}`"),
                    )
                    .with_hint("UPPERCASE bindings are deeply immutable"),
                );
            }
        }
        _ => {}
    }
}

fn check_expr(expr: &Expr, consts: &HashSet<String>, in_py: bool, diags: &mut Vec<Diagnostic>) {
    match &expr.kind {
        ExprKind::Call { func, args, kwargs } => {
            if !in_py
                && let ExprKind::Name(name) = &func.kind
                && TIER3_BUILTINS.contains(&name.as_str())
            {
                diags.push(
                    Diagnostic::error(
                        "E003",
                        &expr.span.file,
                        expr.span.line,
                        expr.span.col,
                        format!("`{name}()` is forbidden in @native zone"),
                    )
                    .with_hint("move into a @py(unsafe=True) function with Capability Lock"),
                );
            }
            if let ExprKind::Attribute { value, attr } = &func.kind
                && let ExprKind::Name(name) = &value.kind
                && (is_upper_snake_case(name) || consts.contains(name))
                && MUTATING_METHODS.contains(&attr.as_str())
            {
                diags.push(
                    Diagnostic::error(
                        "E002",
                        &expr.span.file,
                        expr.span.line,
                        expr.span.col,
                        format!(
                            "cannot call mutating method `{attr}()` on UPPERCASE const `{name}`"
                        ),
                    )
                    .with_hint("UPPERCASE bindings are deeply immutable"),
                );
            }
            check_expr(func, consts, in_py, diags);
            for a in args {
                check_expr(a, consts, in_py, diags);
            }
            for (_, v) in kwargs {
                check_expr(v, consts, in_py, diags);
            }
        }
        ExprKind::BinOp { left, right, .. } => {
            check_expr(left, consts, in_py, diags);
            check_expr(right, consts, in_py, diags);
        }
        ExprKind::UnaryOp { operand, .. } => check_expr(operand, consts, in_py, diags),
        ExprKind::BoolOp { values, .. } => {
            for v in values {
                check_expr(v, consts, in_py, diags);
            }
        }
        ExprKind::Compare {
            left, comparators, ..
        } => {
            check_expr(left, consts, in_py, diags);
            for c in comparators {
                check_expr(c, consts, in_py, diags);
            }
        }
        ExprKind::List(elts) | ExprKind::Tuple(elts) => {
            for e in elts {
                check_expr(e, consts, in_py, diags);
            }
        }
        ExprKind::Dict(entries) => {
            for (k, v) in entries {
                if let Some(ke) = k {
                    check_expr(ke, consts, in_py, diags);
                }
                check_expr(v, consts, in_py, diags);
            }
        }
        ExprKind::Subscript { value, index } => {
            check_expr(value, consts, in_py, diags);
            check_expr(index, consts, in_py, diags);
        }
        ExprKind::Attribute { value, .. } => check_expr(value, consts, in_py, diags),
        ExprKind::FString(parts) => {
            for p in parts {
                if let crate::ast::FStringPart::Expr(e) = p {
                    check_expr(e, consts, in_py, diags);
                }
            }
        }
        ExprKind::ListComp { elt, iter, ifs, .. } => {
            check_expr(elt, consts, in_py, diags);
            check_expr(iter, consts, in_py, diags);
            for cond in ifs {
                check_expr(cond, consts, in_py, diags);
            }
        }
        ExprKind::IfExp { test, body, orelse } => {
            check_expr(test, consts, in_py, diags);
            check_expr(body, consts, in_py, diags);
            check_expr(orelse, consts, in_py, diags);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_module;

    #[test]
    fn upper_snake_case_detection() {
        assert!(is_upper_snake_case("TAX_RATE"));
        assert!(is_upper_snake_case("MAX_RETRY"));
        assert!(is_upper_snake_case("ITEMS"));
        assert!(!is_upper_snake_case("tax_rate"));
        assert!(!is_upper_snake_case("User"));
        assert!(!is_upper_snake_case("MyClass"));
    }

    #[test]
    fn rejects_const_reassignment_and_mutation() {
        let src = r#"
TAX_RATE = 0.11
TAX_RATE = 0.12
ITEMS = [1, 2, 3]
ITEMS.append(4)
CONFIG = {"a": 1}
CONFIG["b"] = 2
"#;
        let ast = parse_module(src, "test.py").expect("parse");
        let diags = check_rules(&ast);
        assert_eq!(diags.len(), 3, "got: {diags:?}");
        assert_eq!(diags[0].code, "E001");
        assert_eq!(diags[1].code, "E002");
        assert_eq!(diags[2].code, "E002");
        assert!(
            diags[0]
                .format_compact()
                .contains("test.py:3:1 error[E001]")
        );
    }

    #[test]
    fn rejects_eval_exec_compile_in_native() {
        let src = r#"
def bad():
    return eval("1+1")

@py(unsafe=True)
def ok():
    return eval("1+1")
"#;
        let ast = parse_module(src, "tier3.py").expect("parse");
        let diags = check_rules(&ast);
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert_eq!(diags[0].code, "E003");
    }

    #[test]
    fn parses_tier1_constructs() {
        let src = r#"
from dataclasses import dataclass

TAX_RATE = 0.11

@dataclass
class Item:
    price: float
    qty: int

def calc_total(price: float, qty: int, discount_pct: float) -> float:
    subtotal = price * qty
    discount = subtotal * (discount_pct / 100.0)
    return (subtotal - discount) * (1.0 + TAX_RATE)

def classify(n: int) -> str:
    match n:
        case 0:
            return "zero"
        case 1 | 2:
            return "small"
        case _:
            return f"big:{n}"

def squares(n: int) -> list[int]:
    return [i * i for i in range(0, n) if i % 2 == 0]
"#;
        let ast = parse_module(src, "tier1.py").expect("parse tier1");
        assert!(check_rules(&ast).is_empty());
        assert_eq!(ast.body.len(), 6);
    }
}
