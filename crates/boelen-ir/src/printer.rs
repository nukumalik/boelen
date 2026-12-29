//! Deterministic IR printer suitable for snapshot tests (`F1-06`).

use std::fmt::Write;

use crate::ir::{IrExpr, IrFunction, IrModule, IrStmt, IrStmtKind};

/// Render `module` into a stable human-readable text format.
pub fn print_module(module: &IrModule) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "module {}", module.file);

    for g in &module.globals {
        let _ = writeln!(
            out,
            "  const {}: {:?} = {}",
            g.name,
            g.ty,
            fmt_expr(&g.value)
        );
    }

    for s in &module.structs {
        let fields: Vec<String> = s
            .fields
            .iter()
            .map(|(k, (t, opt))| {
                if *opt {
                    format!("{k}: Option<{t:?}>")
                } else {
                    format!("{k}: {t:?}")
                }
            })
            .collect();
        let _ = writeln!(out, "  struct {} {{ {} }}", s.name, fields.join(", "));
    }

    for f in &module.functions {
        print_fn(f, &mut out);
    }

    if !module.top_level.is_empty() {
        let _ = writeln!(out, "  entry:");
        for stmt in &module.top_level {
            print_stmt(stmt, 4, &mut out);
        }
    }

    out
}

fn print_fn(f: &IrFunction, out: &mut String) {
    let params: Vec<String> = f
        .params
        .iter()
        .map(|(n, t)| format!("{n}: {t:?}"))
        .collect();
    let tag = if f.is_py { "@py " } else { "@native " };
    let _ = writeln!(
        out,
        "  {tag}fn {}({}) -> {:?}:",
        f.name,
        params.join(", "),
        f.return_type
    );
    for stmt in &f.body {
        print_stmt(stmt, 4, out);
    }
}

fn print_stmt(stmt: &IrStmt, indent: usize, out: &mut String) {
    let pad = " ".repeat(indent);
    match &stmt.kind {
        IrStmtKind::Assign {
            target,
            value,
            is_decl,
        } => {
            let kw = if *is_decl { "let " } else { "" };
            let _ = writeln!(out, "{pad}{kw}{target} = {}", fmt_expr(value));
        }
        IrStmtKind::SetField {
            object,
            field,
            value,
        } => {
            let _ = writeln!(out, "{pad}{object}.{field} = {}", fmt_expr(value));
        }
        IrStmtKind::SetIndex {
            object,
            index,
            value,
        } => {
            let _ = writeln!(
                out,
                "{pad}{object}[{}] = {}",
                fmt_expr(index),
                fmt_expr(value)
            );
        }
        IrStmtKind::AugAssign { target, op, value } => {
            let _ = writeln!(out, "{pad}{target} {op:?}= {}", fmt_expr(value));
        }
        IrStmtKind::Return(Some(v)) => {
            let _ = writeln!(out, "{pad}return {}", fmt_expr(v));
        }
        IrStmtKind::Return(None) => {
            let _ = writeln!(out, "{pad}return");
        }
        IrStmtKind::If { test, body, orelse } => {
            let _ = writeln!(out, "{pad}if {}:", fmt_expr(test));
            for s in body {
                print_stmt(s, indent + 2, out);
            }
            if !orelse.is_empty() {
                let _ = writeln!(out, "{pad}else:");
                for s in orelse {
                    print_stmt(s, indent + 2, out);
                }
            }
        }
        IrStmtKind::ForRange {
            var,
            start,
            stop,
            overflow_check,
            body,
            ..
        } => {
            let _ = writeln!(
                out,
                "{pad}for {var} in range({}, {}) [overflow_check={overflow_check}]:",
                fmt_expr(start),
                fmt_expr(stop)
            );
            for s in body {
                print_stmt(s, indent + 2, out);
            }
        }
        IrStmtKind::ForEach { var, iter, body } => {
            let _ = writeln!(out, "{pad}for {var} in {}:", fmt_expr(iter));
            for s in body {
                print_stmt(s, indent + 2, out);
            }
        }
        IrStmtKind::While { test, body } => {
            let _ = writeln!(out, "{pad}while {}:", fmt_expr(test));
            for s in body {
                print_stmt(s, indent + 2, out);
            }
        }
        IrStmtKind::Match { subject, cases } => {
            let _ = writeln!(out, "{pad}match {}:", fmt_expr(subject));
            for (pat, body) in cases {
                let _ = writeln!(out, "{pad}  case {pat:?}:");
                for s in body {
                    print_stmt(s, indent + 4, out);
                }
            }
        }
        IrStmtKind::Try {
            body,
            handler,
            finalbody,
        } => {
            let _ = writeln!(out, "{pad}try:");
            for s in body {
                print_stmt(s, indent + 2, out);
            }
            if !handler.is_empty() {
                let _ = writeln!(out, "{pad}except:");
                for s in handler {
                    print_stmt(s, indent + 2, out);
                }
            }
            if !finalbody.is_empty() {
                let _ = writeln!(out, "{pad}finally:");
                for s in finalbody {
                    print_stmt(s, indent + 2, out);
                }
            }
        }
        IrStmtKind::With { var, context, body } => {
            let _ = writeln!(out, "{pad}with {} as {var:?}:", fmt_expr(context));
            for s in body {
                print_stmt(s, indent + 2, out);
            }
        }
        IrStmtKind::Expr(e) => {
            let _ = writeln!(out, "{pad}{}", fmt_expr(e));
        }
        IrStmtKind::Raise(e) => {
            let _ = writeln!(out, "{pad}raise {:?}", e.as_ref().map(fmt_expr));
        }
        IrStmtKind::Break => {
            let _ = writeln!(out, "{pad}break");
        }
        IrStmtKind::Continue => {
            let _ = writeln!(out, "{pad}continue");
        }
        IrStmtKind::Pass => {}
    }
}

fn fmt_expr(expr: &IrExpr) -> String {
    match expr {
        IrExpr::Int(v) => v.to_string(),
        IrExpr::Float(v) => format!("{v}"),
        IrExpr::Bool(b) => b.to_string(),
        IrExpr::Str(s) => format!("{s:?}"),
        IrExpr::None => "None".to_string(),
        IrExpr::Var(n) => n.clone(),
        IrExpr::BinOp { left, op, right } => {
            format!("({} {op:?} {})", fmt_expr(left), fmt_expr(right))
        }
        IrExpr::UnaryOp { op, operand } => format!("({op:?} {})", fmt_expr(operand)),
        IrExpr::BoolOp { op, values } => {
            let parts: Vec<String> = values.iter().map(fmt_expr).collect();
            format!("({})", parts.join(&format!(" {op:?} ")))
        }
        IrExpr::Compare { left, op, right } => {
            format!("({} {op:?} {})", fmt_expr(left), fmt_expr(right))
        }
        IrExpr::Call { func, args } => {
            let parts: Vec<String> = args.iter().map(fmt_expr).collect();
            format!("{func}({})", parts.join(", "))
        }
        IrExpr::MethodCall {
            object,
            method,
            args,
        } => {
            let parts: Vec<String> = args.iter().map(fmt_expr).collect();
            format!("{}.{method}({})", fmt_expr(object), parts.join(", "))
        }
        IrExpr::Field { object, field } => format!("{}.{field}", fmt_expr(object)),
        IrExpr::Index { object, index } => format!("{}[{}]", fmt_expr(object), fmt_expr(index)),
        IrExpr::List(elts) => {
            let parts: Vec<String> = elts.iter().map(fmt_expr).collect();
            format!("[{}]", parts.join(", "))
        }
        IrExpr::Dict(entries) => {
            let parts: Vec<String> = entries
                .iter()
                .map(|(k, v)| format!("{}: {}", fmt_expr(k), fmt_expr(v)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
        IrExpr::FString(parts) => format!("f\"{parts:?}\""),
        IrExpr::IfExp { test, body, orelse } => {
            format!(
                "({} if {} else {})",
                fmt_expr(body),
                fmt_expr(test),
                fmt_expr(orelse)
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower_module;
    use boelen_frontend::parse_module;
    use boelen_types::infer_module;

    #[test]
    fn lowers_and_prints_calc_total_ir() {
        let src = r#"
TAX_RATE = 0.11

def calc_total(price: float, qty: int, discount_pct: float) -> float:
    subtotal = price * qty
    discount = subtotal * (discount_pct / 100.0)
    return (subtotal - discount) * (1.0 + TAX_RATE)
"#;
        let ast = parse_module(src, "checkout.py").expect("parse");
        let typed = infer_module(&ast);
        let ir = lower_module(&ast, &typed);
        let printed = print_module(&ir);
        assert!(printed.contains("const TAX_RATE: F64 = 0.11"));
        assert!(printed.contains("@native fn calc_total("));
        assert!(printed.contains("let subtotal ="));
        assert!(printed.contains("return "));
    }
}
