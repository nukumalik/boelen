//! C11 emitter for [`IrModule`] with `#line` directives and `.bsmap` generation (`F1-08`).

use std::collections::BTreeMap;
use std::fmt::Write;

use boelen_frontend::{BinOp, BoolOp, CmpOp, Pattern, UnaryOp};
use boelen_ir::{IrExpr, IrFPart, IrFunction, IrModule, IrStmt, IrStmtKind};
use boelen_types::LoweredType;

use crate::bsmap::SourceMap;

/// Output of C11 emission: generated C source and compact `.bsmap`.
#[derive(Debug, Clone)]
pub struct EmitOutput {
    pub c_source: String,
    pub source_map: SourceMap,
}

/// Emit clean, warning-free C11 source from an [`IrModule`].
pub fn emit_c(module: &IrModule) -> EmitOutput {
    let mut out = String::new();
    let mut smap = SourceMap::new(&module.file);

    let _ = writeln!(out, "#include \"boelen_rt.h\"");
    let _ = writeln!(out, "#include <math.h>");
    let _ = writeln!(out);

    // Emit global UPPER_SNAKE_CASE constants.
    for g in &module.globals {
        let c_line = count_lines(&out);
        smap.record(c_line, g.line);
        let _ = writeln!(out, "#line {} \"{}\"", g.line, escape_c_str(&module.file));
        let _ = writeln!(
            out,
            "static const {} {} = {};",
            c_type(&g.ty),
            g.name,
            emit_expr(&g.value, &BTreeMap::new(), &BTreeMap::new())
        );
    }
    if !module.globals.is_empty() {
        let _ = writeln!(out);
    }

    // Emit structs (dataclasses & Unified Shape Structs).
    for s in &module.structs {
        let _ = writeln!(out, "typedef struct {{");
        for (fname, (fty, opt)) in &s.fields {
            if *opt {
                let _ = writeln!(out, "    bool has_{fname};");
            }
            let _ = writeln!(out, "    {} {fname};", c_type(fty));
        }
        let _ = writeln!(out, "}} {};", s.name);
        let _ = writeln!(out);
    }

    // Build function return type map for print/expression typing.
    let mut fn_rets: BTreeMap<String, LoweredType> = BTreeMap::new();
    for f in &module.functions {
        fn_rets.insert(f.name.clone(), f.return_type.clone());
    }

    // Forward declarations.
    for f in &module.functions {
        if f.is_py {
            continue;
        }
        let params = fmt_params(&f.params);
        let _ = writeln!(
            out,
            "static {} {}({params});",
            c_type(&f.return_type),
            f.name
        );
    }
    if !module.functions.is_empty() {
        let _ = writeln!(out);
    }

    // Function definitions.
    for f in &module.functions {
        if f.is_py {
            continue;
        }
        emit_fn(f, &module.file, &fn_rets, &mut out, &mut smap);
    }

    // Entry point `main()`.
    let _ = writeln!(out, "int main(void) {{");
    let mut top_types: BTreeMap<String, LoweredType> = BTreeMap::new();
    for g in &module.globals {
        top_types.insert(g.name.clone(), g.ty.clone());
    }
    for stmt in &module.top_level {
        emit_stmt(stmt, 1, &mut top_types, &fn_rets, &mut out, &mut smap);
    }
    let _ = writeln!(out, "    return 0;");
    let _ = writeln!(out, "}}");

    EmitOutput {
        c_source: out,
        source_map: smap,
    }
}

fn fmt_params(params: &[(String, LoweredType)]) -> String {
    if params.is_empty() {
        "void".to_string()
    } else {
        params
            .iter()
            .map(|(n, t)| format!("{} {n}", c_type(t)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn c_type(ty: &LoweredType) -> &'static str {
    match ty {
        LoweredType::I64 => "int64_t",
        LoweredType::F64 => "double",
        LoweredType::Bool => "bool",
        LoweredType::Str => "const char*",
        LoweredType::Unit => "void",
        _ => "int64_t",
    }
}

fn count_lines(s: &str) -> usize {
    s.bytes().filter(|&b| b == b'\n').count() + 1
}

fn escape_c_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn emit_fn(
    f: &IrFunction,
    py_file: &str,
    fn_rets: &BTreeMap<String, LoweredType>,
    out: &mut String,
    smap: &mut SourceMap,
) {
    let c_line = count_lines(out);
    smap.record(c_line, f.line);
    let _ = writeln!(out, "#line {} \"{}\"", f.line, escape_c_str(py_file));
    let _ = writeln!(
        out,
        "static {} {}({}) {{",
        c_type(&f.return_type),
        f.name,
        fmt_params(&f.params)
    );

    let mut local_types: BTreeMap<String, LoweredType> = BTreeMap::new();
    for (n, t) in &f.params {
        local_types.insert(n.clone(), t.clone());
    }
    for (n, (t, _)) in &f.locals {
        local_types.insert(n.clone(), t.clone());
    }

    for stmt in &f.body {
        emit_stmt(stmt, 1, &mut local_types, fn_rets, out, smap);
    }
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
}

fn emit_stmt(
    stmt: &IrStmt,
    depth: usize,
    var_types: &mut BTreeMap<String, LoweredType>,
    fn_rets: &BTreeMap<String, LoweredType>,
    out: &mut String,
    smap: &mut SourceMap,
) {
    let pad = "    ".repeat(depth);
    let c_line = count_lines(out);
    smap.record(c_line, stmt.line);

    match &stmt.kind {
        IrStmtKind::Assign {
            target,
            value,
            is_decl,
        } => {
            let inferred = infer_ir_expr_type(value, var_types, fn_rets);
            let ty = var_types.get(target).cloned().unwrap_or(inferred.clone());
            if !var_types.contains_key(target) {
                var_types.insert(target.clone(), inferred);
            }
            if *is_decl {
                let _ = writeln!(
                    out,
                    "{pad}{} {target} = {};",
                    c_type(&ty),
                    emit_expr(value, var_types, fn_rets)
                );
            } else {
                let _ = writeln!(
                    out,
                    "{pad}{target} = {};",
                    emit_expr(value, var_types, fn_rets)
                );
            }
        }
        IrStmtKind::AugAssign { target, op, value } => {
            let _ = writeln!(
                out,
                "{pad}{target} {}= {};",
                c_binop(*op),
                emit_expr(value, var_types, fn_rets)
            );
        }
        IrStmtKind::Return(Some(v)) => {
            let _ = writeln!(out, "{pad}return {};", emit_expr(v, var_types, fn_rets));
        }
        IrStmtKind::Return(None) => {
            let _ = writeln!(out, "{pad}return;");
        }
        IrStmtKind::If { test, body, orelse } => {
            let _ = writeln!(out, "{pad}if ({}) {{", emit_expr(test, var_types, fn_rets));
            for s in body {
                emit_stmt(s, depth + 1, var_types, fn_rets, out, smap);
            }
            if !orelse.is_empty() {
                let _ = writeln!(out, "{pad}}} else {{");
                for s in orelse {
                    emit_stmt(s, depth + 1, var_types, fn_rets, out, smap);
                }
            }
            let _ = writeln!(out, "{pad}}}");
        }
        IrStmtKind::ForRange {
            var,
            start,
            stop,
            step,
            body,
            ..
        } => {
            var_types.insert(var.clone(), LoweredType::I64);
            let _ = writeln!(
                out,
                "{pad}for (int64_t {var} = {}; {var} < {}; {var} += {}) {{",
                emit_expr(start, var_types, fn_rets),
                emit_expr(stop, var_types, fn_rets),
                emit_expr(step, var_types, fn_rets),
            );
            for s in body {
                emit_stmt(s, depth + 1, var_types, fn_rets, out, smap);
            }
            let _ = writeln!(out, "{pad}}}");
        }
        IrStmtKind::While { test, body } => {
            let _ = writeln!(
                out,
                "{pad}while ({}) {{",
                emit_expr(test, var_types, fn_rets)
            );
            for s in body {
                emit_stmt(s, depth + 1, var_types, fn_rets, out, smap);
            }
            let _ = writeln!(out, "{pad}}}");
        }
        IrStmtKind::Match { subject, cases } => {
            let subj_expr = emit_expr(subject, var_types, fn_rets);
            for (idx, (pat, body)) in cases.iter().enumerate() {
                let kw = if idx == 0 { "if" } else { "else if" };
                match pat {
                    Pattern::Wildcard => {
                        if idx == 0 {
                            let _ = writeln!(out, "{pad}{{");
                        } else {
                            let _ = writeln!(out, "{pad}else {{");
                        }
                    }
                    other => {
                        let cond = emit_pattern_cond(&subj_expr, other);
                        let _ = writeln!(out, "{pad}{kw} ({cond}) {{");
                    }
                }
                for s in body {
                    emit_stmt(s, depth + 1, var_types, fn_rets, out, smap);
                }
                let _ = writeln!(out, "{pad}}}");
            }
        }
        IrStmtKind::Try {
            body,
            handler: _,
            finalbody,
        } => {
            let _ = writeln!(out, "{pad}{{ /* try */");
            for s in body {
                emit_stmt(s, depth + 1, var_types, fn_rets, out, smap);
            }
            let _ = writeln!(out, "{pad}}}");
            if !finalbody.is_empty() {
                let _ = writeln!(out, "{pad}{{ /* finally */");
                for s in finalbody {
                    emit_stmt(s, depth + 1, var_types, fn_rets, out, smap);
                }
                let _ = writeln!(out, "{pad}}}");
            }
        }
        IrStmtKind::With { body, .. } => {
            let _ = writeln!(out, "{pad}{{ /* with */");
            for s in body {
                emit_stmt(s, depth + 1, var_types, fn_rets, out, smap);
            }
            let _ = writeln!(out, "{pad}}}");
        }
        IrStmtKind::Expr(IrExpr::Call { func, args }) if func == "print" => {
            emit_print(args, &pad, var_types, fn_rets, out);
        }
        IrStmtKind::Expr(e) => {
            let _ = writeln!(out, "{pad}(void)({});", emit_expr(e, var_types, fn_rets));
        }
        IrStmtKind::Break => {
            let _ = writeln!(out, "{pad}break;");
        }
        IrStmtKind::Continue => {
            let _ = writeln!(out, "{pad}continue;");
        }
        _ => {}
    }
}

fn emit_print(
    args: &[IrExpr],
    pad: &str,
    var_types: &BTreeMap<String, LoweredType>,
    fn_rets: &BTreeMap<String, LoweredType>,
    out: &mut String,
) {
    for (idx, arg) in args.iter().enumerate() {
        if idx > 0 {
            let _ = writeln!(out, "{pad}printf(\" \");");
        }
        match arg {
            IrExpr::FString(parts) => {
                for p in parts {
                    match p {
                        IrFPart::Literal(s) => {
                            let _ = writeln!(out, "{pad}printf(\"%s\", \"{}\");", escape_c_str(s));
                        }
                        IrFPart::Expr(e) => {
                            emit_print_single(e, pad, var_types, fn_rets, out);
                        }
                    }
                }
            }
            other => emit_print_single(other, pad, var_types, fn_rets, out),
        }
    }
    let _ = writeln!(out, "{pad}printf(\"\\n\");");
}

fn emit_print_single(
    expr: &IrExpr,
    pad: &str,
    var_types: &BTreeMap<String, LoweredType>,
    fn_rets: &BTreeMap<String, LoweredType>,
    out: &mut String,
) {
    let ty = infer_ir_expr_type(expr, var_types, fn_rets);
    let rendered = emit_expr(expr, var_types, fn_rets);
    match ty {
        LoweredType::I64 => {
            let _ = writeln!(out, "{pad}printf(\"%lld\", (long long)({rendered}));");
        }
        LoweredType::F64 => {
            let _ = writeln!(out, "{pad}boelen_print_float({rendered});");
        }
        LoweredType::Bool => {
            let _ = writeln!(out, "{pad}boelen_print_bool({rendered});");
        }
        LoweredType::Str => {
            let _ = writeln!(out, "{pad}printf(\"%s\", {rendered});");
        }
        _ => {
            let _ = writeln!(out, "{pad}printf(\"%lld\", (long long)({rendered}));");
        }
    }
}

fn emit_pattern_cond(subj: &str, pat: &Pattern) -> String {
    match pat {
        Pattern::Int(v) => format!("({subj}) == {v}LL"),
        Pattern::Float(v) => format!("({subj}) == {v}"),
        Pattern::Bool(b) => format!("({subj}) == {b}"),
        Pattern::Str(s) => format!("strcmp({subj}, \"{}\") == 0", escape_c_str(s)),
        Pattern::Or(pats) => pats
            .iter()
            .map(|p| format!("({})", emit_pattern_cond(subj, p)))
            .collect::<Vec<_>>()
            .join(" || "),
        _ => "true".to_string(),
    }
}

fn infer_ir_expr_type(
    expr: &IrExpr,
    var_types: &BTreeMap<String, LoweredType>,
    fn_rets: &BTreeMap<String, LoweredType>,
) -> LoweredType {
    match expr {
        IrExpr::Int(_) => LoweredType::I64,
        IrExpr::Float(_) => LoweredType::F64,
        IrExpr::Bool(_) => LoweredType::Bool,
        IrExpr::Str(_) | IrExpr::FString(_) => LoweredType::Str,
        IrExpr::Var(n) => var_types.get(n).cloned().unwrap_or(LoweredType::I64),
        IrExpr::BinOp { left, op, right } => {
            if *op == BinOp::Div {
                return LoweredType::F64;
            }
            let lt = infer_ir_expr_type(left, var_types, fn_rets);
            let rt = infer_ir_expr_type(right, var_types, fn_rets);
            if lt == LoweredType::F64 || rt == LoweredType::F64 {
                LoweredType::F64
            } else {
                LoweredType::I64
            }
        }
        IrExpr::UnaryOp { op, operand } => match op {
            UnaryOp::Not => LoweredType::Bool,
            _ => infer_ir_expr_type(operand, var_types, fn_rets),
        },
        IrExpr::Compare { .. } | IrExpr::BoolOp { .. } => LoweredType::Bool,
        IrExpr::Call { func, .. } => fn_rets.get(func).cloned().unwrap_or(LoweredType::I64),
        IrExpr::IfExp { body, .. } => infer_ir_expr_type(body, var_types, fn_rets),
        _ => LoweredType::I64,
    }
}

fn emit_expr(
    expr: &IrExpr,
    var_types: &BTreeMap<String, LoweredType>,
    fn_rets: &BTreeMap<String, LoweredType>,
) -> String {
    match expr {
        IrExpr::Int(v) => format!("{v}LL"),
        IrExpr::Float(v) => {
            let s = format!("{v}");
            if s.contains('.') || s.contains('e') || s.contains('E') {
                s
            } else {
                format!("{s}.0")
            }
        }
        IrExpr::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        IrExpr::Str(s) => format!("\"{}\"", escape_c_str(s)),
        IrExpr::None => "0".to_string(),
        IrExpr::Var(n) => n.clone(),
        IrExpr::BinOp { left, op, right } => {
            let l = emit_expr(left, var_types, fn_rets);
            let r = emit_expr(right, var_types, fn_rets);
            match op {
                BinOp::Div => format!("((double)({l}) / (double)({r}))"),
                BinOp::FloorDiv => format!("((int64_t)({l}) / (int64_t)({r}))"),
                BinOp::Pow => format!("pow((double)({l}), (double)({r}))"),
                other => format!("(({l}) {} ({r}))", c_binop(*other)),
            }
        }
        IrExpr::UnaryOp { op, operand } => {
            let inner = emit_expr(operand, var_types, fn_rets);
            let sym = match op {
                UnaryOp::Neg => "-",
                UnaryOp::Pos => "+",
                UnaryOp::Not => "!",
                UnaryOp::Invert => "~",
            };
            format!("({sym}({inner}))")
        }
        IrExpr::BoolOp { op, values } => {
            let sym = match op {
                BoolOp::And => " && ",
                BoolOp::Or => " || ",
            };
            format!(
                "({})",
                values
                    .iter()
                    .map(|v| emit_expr(v, var_types, fn_rets))
                    .collect::<Vec<_>>()
                    .join(sym)
            )
        }
        IrExpr::Compare { left, op, right } => {
            let l = emit_expr(left, var_types, fn_rets);
            let r = emit_expr(right, var_types, fn_rets);
            let lt = infer_ir_expr_type(left, var_types, fn_rets);
            if lt == LoweredType::Str && matches!(op, CmpOp::Eq | CmpOp::NotEq) {
                let cmp = if *op == CmpOp::Eq { "==" } else { "!=" };
                return format!("(strcmp({l}, {r}) {cmp} 0)");
            }
            let sym = match op {
                CmpOp::Eq | CmpOp::Is => "==",
                CmpOp::NotEq | CmpOp::IsNot => "!=",
                CmpOp::Lt => "<",
                CmpOp::LtE => "<=",
                CmpOp::Gt => ">",
                CmpOp::GtE => ">=",
                _ => "==",
            };
            format!("(({l}) {sym} ({r}))")
        }
        IrExpr::Call { func, args } => {
            let rendered: Vec<String> = args
                .iter()
                .map(|a| emit_expr(a, var_types, fn_rets))
                .collect();
            format!("{func}({})", rendered.join(", "))
        }
        IrExpr::IfExp { test, body, orelse } => format!(
            "(({}) ? ({}) : ({}))",
            emit_expr(test, var_types, fn_rets),
            emit_expr(body, var_types, fn_rets),
            emit_expr(orelse, var_types, fn_rets)
        ),
        _ => "0".to_string(),
    }
}

fn c_binop(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::FloorDiv => "/",
        BinOp::Mod => "%",
        BinOp::Pow => "*",
        BinOp::BitAnd => "&",
        BinOp::BitOr => "|",
        BinOp::BitXor => "^",
        BinOp::LShift => "<<",
        BinOp::RShift => ">>",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_frontend::parse_module;
    use boelen_ir::lower_module;
    use boelen_types::infer_module;

    #[test]
    fn emits_c11_with_line_directive_and_bsmap() {
        let src = r#"
TAX_RATE = 0.11

def calc_total(price: float, qty: int, discount_pct: float) -> float:
    subtotal = price * qty
    discount = subtotal * (discount_pct / 100.0)
    return (subtotal - discount) * (1.0 + TAX_RATE)

print(calc_total(100.0, 2, 10.0))
"#;
        let ast = parse_module(src, "checkout.py").expect("parse");
        let typed = infer_module(&ast);
        let ir = lower_module(&ast, &typed);
        let emitted = emit_c(&ir);
        assert!(emitted.c_source.contains("#line "));
        assert!(
            emitted
                .c_source
                .contains("static const double TAX_RATE = 0.11;")
        );
        assert!(emitted.c_source.contains("static double calc_total("));
        assert!(
            emitted
                .source_map
                .encode()
                .starts_with("boelen-bsmap/v1 checkout.py")
        );
    }
}
