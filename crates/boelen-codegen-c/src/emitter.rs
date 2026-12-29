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
    let _ = writeln!(out, "#include <string.h>");
    let _ = writeln!(out);
    let mut line_no: usize = 5;

    // Emit global UPPER_SNAKE_CASE constants.
    for g in &module.globals {
        smap.record(line_no, g.line);
        let _ = writeln!(out, "#line {} \"{}\"", g.line, escape_c_str(&module.file));
        let _ = writeln!(
            out,
            "static const {} {} = {};",
            c_type(&g.ty),
            c_ident(&g.name),
            emit_expr(&g.value, &BTreeMap::new(), &BTreeMap::new())
        );
        line_no += 2;
    }
    if !module.globals.is_empty() {
        let _ = writeln!(out);
        line_no += 1;
    }

    // Emit structs (dataclasses & Unified Shape Structs).
    for s in &module.structs {
        let _ = writeln!(out, "typedef struct {{");
        line_no += 1;
        for (fname, (fty, opt)) in &s.fields {
            if *opt {
                let _ = writeln!(out, "    bool has_{fname};");
                line_no += 1;
            }
            let _ = writeln!(out, "    {} {fname};", c_type(fty));
            line_no += 1;
        }
        let _ = writeln!(out, "}} {};", c_ident(&s.name));
        let _ = writeln!(out);
        line_no += 2;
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
            c_ident(&f.name)
        );
        line_no += 1;
    }
    if !module.functions.is_empty() {
        let _ = writeln!(out);
        line_no += 1;
    }

    // Function definitions.
    for f in &module.functions {
        if f.is_py {
            continue;
        }
        emit_fn(f, &module.file, &fn_rets, &mut out, &mut line_no, &mut smap);
    }

    // Entry point `main()`.
    let _ = writeln!(out, "int main(void) {{");
    line_no += 1;
    let mut top_types: BTreeMap<String, LoweredType> = BTreeMap::new();
    for g in &module.globals {
        top_types.insert(g.name.clone(), g.ty.clone());
    }
    for stmt in &module.top_level {
        emit_stmt(
            stmt,
            1,
            &mut top_types,
            &fn_rets,
            &mut out,
            &mut line_no,
            &mut smap,
        );
    }
    let _ = writeln!(out, "    return 0;");
    let _ = writeln!(out, "}}");

    EmitOutput {
        c_source: out,
        source_map: smap,
    }
}

fn c_ident(name: &str) -> String {
    match name {
        "auto" | "break" | "case" | "char" | "const" | "continue" | "default" | "do" | "double"
        | "else" | "enum" | "extern" | "float" | "for" | "goto" | "if" | "inline" | "int"
        | "long" | "register" | "restrict" | "return" | "short" | "signed" | "sizeof"
        | "static" | "struct" | "switch" | "typedef" | "union" | "unsigned" | "void"
        | "volatile" | "while" | "main" => format!("_bln_kw_{name}"),
        other => other.to_string(),
    }
}

fn fmt_params(params: &[(String, LoweredType)]) -> String {
    if params.is_empty() {
        "void".to_string()
    } else {
        params
            .iter()
            .map(|(n, t)| format!("{} {}", c_type(t), c_ident(n)))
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

fn escape_c_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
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
    line_no: &mut usize,
    smap: &mut SourceMap,
) {
    smap.record(*line_no, f.line);
    let _ = writeln!(out, "#line {} \"{}\"", f.line, escape_c_str(py_file));
    let _ = writeln!(
        out,
        "static {} {}({}) {{",
        c_type(&f.return_type),
        c_ident(&f.name),
        fmt_params(&f.params)
    );
    *line_no += 2;

    let mut local_types: BTreeMap<String, LoweredType> = BTreeMap::new();
    for (n, t) in &f.params {
        local_types.insert(n.clone(), t.clone());
    }
    for (n, (t, _)) in &f.locals {
        local_types.insert(n.clone(), t.clone());
    }

    for stmt in &f.body {
        emit_stmt(stmt, 1, &mut local_types, fn_rets, out, line_no, smap);
    }
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
    *line_no += 2;
}

fn emit_stmt(
    stmt: &IrStmt,
    depth: usize,
    var_types: &mut BTreeMap<String, LoweredType>,
    fn_rets: &BTreeMap<String, LoweredType>,
    out: &mut String,
    line_no: &mut usize,
    smap: &mut SourceMap,
) {
    let pad = "    ".repeat(depth);
    smap.record(*line_no, stmt.line);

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
            let ident = c_ident(target);
            if *is_decl {
                let _ = writeln!(
                    out,
                    "{pad}{} {ident} = {};",
                    c_type(&ty),
                    emit_expr(value, var_types, fn_rets)
                );
            } else {
                let _ = writeln!(
                    out,
                    "{pad}{ident} = {};",
                    emit_expr(value, var_types, fn_rets)
                );
            }
            *line_no += 1;
        }
        IrStmtKind::AugAssign { target, op, value } => {
            let ident = c_ident(target);
            let rhs = emit_expr(value, var_types, fn_rets);
            match op {
                BinOp::Pow => {
                    let _ = writeln!(
                        out,
                        "{pad}{ident} = pow((double)({ident}), (double)({rhs}));"
                    );
                }
                BinOp::FloorDiv => {
                    let _ = writeln!(
                        out,
                        "{pad}{ident} = (int64_t)floor((double)({ident}) / (double)({rhs}));"
                    );
                }
                BinOp::Mod => {
                    let _ = writeln!(
                        out,
                        "{pad}{ident} = (({ident} % ({rhs})) + ({rhs})) % ({rhs});"
                    );
                }
                other => {
                    let _ = writeln!(out, "{pad}{ident} {}= {rhs};", c_binop(*other));
                }
            }
            *line_no += 1;
        }
        IrStmtKind::Return(Some(v)) => {
            let _ = writeln!(out, "{pad}return {};", emit_expr(v, var_types, fn_rets));
            *line_no += 1;
        }
        IrStmtKind::Return(None) => {
            let _ = writeln!(out, "{pad}return;");
            *line_no += 1;
        }
        IrStmtKind::If { test, body, orelse } => {
            let _ = writeln!(out, "{pad}if ({}) {{", emit_expr(test, var_types, fn_rets));
            *line_no += 1;
            let mut body_types = var_types.clone();
            for s in body {
                emit_stmt(s, depth + 1, &mut body_types, fn_rets, out, line_no, smap);
            }
            if !orelse.is_empty() {
                let _ = writeln!(out, "{pad}}} else {{");
                *line_no += 1;
                let mut else_types = var_types.clone();
                for s in orelse {
                    emit_stmt(s, depth + 1, &mut else_types, fn_rets, out, line_no, smap);
                }
            }
            let _ = writeln!(out, "{pad}}}");
            *line_no += 1;
        }
        IrStmtKind::ForRange {
            var,
            start,
            stop,
            step,
            body,
            ..
        } => {
            let mut loop_types = var_types.clone();
            loop_types.insert(var.clone(), LoweredType::I64);
            let ident = c_ident(var);
            let stop_tmp = format!("_bln_stop_{ident}_{}", *line_no);
            let step_tmp = format!("_bln_step_{ident}_{}", *line_no);
            let _ = writeln!(
                out,
                "{pad}{{ int64_t {stop_tmp} = {}; int64_t {step_tmp} = {};",
                emit_expr(stop, &loop_types, fn_rets),
                emit_expr(step, &loop_types, fn_rets),
            );
            let _ = writeln!(
                out,
                "{pad}for (int64_t {ident} = {}; ({step_tmp} > 0) ? ({ident} < {stop_tmp}) : (({step_tmp} < 0) ? ({ident} > {stop_tmp}) : 0); {ident} += {step_tmp}) {{",
                emit_expr(start, &loop_types, fn_rets),
            );
            *line_no += 2;
            for s in body {
                emit_stmt(s, depth + 1, &mut loop_types, fn_rets, out, line_no, smap);
            }
            let _ = writeln!(out, "{pad}}} }}");
            *line_no += 1;
        }
        IrStmtKind::While { test, body } => {
            let _ = writeln!(
                out,
                "{pad}while ({}) {{",
                emit_expr(test, var_types, fn_rets)
            );
            *line_no += 1;
            let mut loop_types = var_types.clone();
            for s in body {
                emit_stmt(s, depth + 1, &mut loop_types, fn_rets, out, line_no, smap);
            }
            let _ = writeln!(out, "{pad}}}");
            *line_no += 1;
        }
        IrStmtKind::Match { subject, cases } => {
            let subj_ty = infer_ir_expr_type(subject, var_types, fn_rets);
            let subj_tmp = format!("_bln_match_{}", *line_no);
            let _ = writeln!(
                out,
                "{pad}{{ {} {subj_tmp} = {};",
                c_type(&subj_ty),
                emit_expr(subject, var_types, fn_rets)
            );
            *line_no += 1;
            let mut emitted_any = false;
            for (pat, body) in cases {
                match pat {
                    Pattern::Wildcard => {
                        if emitted_any {
                            let _ = writeln!(out, "{pad}else {{");
                        } else {
                            let _ = writeln!(out, "{pad}{{");
                        }
                        *line_no += 1;
                        let mut case_types = var_types.clone();
                        for s in body {
                            emit_stmt(s, depth + 1, &mut case_types, fn_rets, out, line_no, smap);
                        }
                        let _ = writeln!(out, "{pad}}}");
                        *line_no += 1;
                        // Wildcard matches everything; subsequent arms are unreachable.
                        break;
                    }
                    other => {
                        let kw = if emitted_any { "else if" } else { "if" };
                        let cond = emit_pattern_cond(&subj_tmp, other);
                        let _ = writeln!(out, "{pad}{kw} ({cond}) {{");
                        *line_no += 1;
                        let mut case_types = var_types.clone();
                        for s in body {
                            emit_stmt(s, depth + 1, &mut case_types, fn_rets, out, line_no, smap);
                        }
                        let _ = writeln!(out, "{pad}}}");
                        *line_no += 1;
                        emitted_any = true;
                    }
                }
            }
            let _ = writeln!(out, "{pad}}}");
            *line_no += 1;
        }
        IrStmtKind::Try {
            body,
            handler: _,
            finalbody,
        } => {
            let _ = writeln!(out, "{pad}{{ /* try */");
            *line_no += 1;
            let mut try_types = var_types.clone();
            for s in body {
                emit_stmt(s, depth + 1, &mut try_types, fn_rets, out, line_no, smap);
            }
            let _ = writeln!(out, "{pad}}}");
            *line_no += 1;
            if !finalbody.is_empty() {
                let _ = writeln!(out, "{pad}{{ /* finally */");
                *line_no += 1;
                let mut fin_types = var_types.clone();
                for s in finalbody {
                    emit_stmt(s, depth + 1, &mut fin_types, fn_rets, out, line_no, smap);
                }
                let _ = writeln!(out, "{pad}}}");
                *line_no += 1;
            }
        }
        IrStmtKind::With { body, .. } => {
            let _ = writeln!(out, "{pad}{{ /* with */");
            *line_no += 1;
            let mut with_types = var_types.clone();
            for s in body {
                emit_stmt(s, depth + 1, &mut with_types, fn_rets, out, line_no, smap);
            }
            let _ = writeln!(out, "{pad}}}");
            *line_no += 1;
        }
        IrStmtKind::Expr(IrExpr::Call { func, args }) if func == "print" => {
            *line_no += emit_print(args, &pad, var_types, fn_rets, out);
        }
        IrStmtKind::Expr(e) => {
            let _ = writeln!(out, "{pad}(void)({});", emit_expr(e, var_types, fn_rets));
            *line_no += 1;
        }
        IrStmtKind::Break => {
            let _ = writeln!(out, "{pad}break;");
            *line_no += 1;
        }
        IrStmtKind::Continue => {
            let _ = writeln!(out, "{pad}continue;");
            *line_no += 1;
        }
        IrStmtKind::Pass => {}
        other => {
            let _ = writeln!(
                out,
                "{pad}#error \"boelen-codegen-c: unsupported IR statement: {:?}\"",
                std::mem::discriminant(other)
            );
            *line_no += 1;
        }
    }
}

fn emit_print(
    args: &[IrExpr],
    pad: &str,
    var_types: &BTreeMap<String, LoweredType>,
    fn_rets: &BTreeMap<String, LoweredType>,
    out: &mut String,
) -> usize {
    let mut lines = 0usize;
    for (idx, arg) in args.iter().enumerate() {
        if idx > 0 {
            let _ = writeln!(out, "{pad}printf(\" \");");
            lines += 1;
        }
        match arg {
            IrExpr::FString(parts) => {
                for p in parts {
                    match p {
                        IrFPart::Literal(s) => {
                            let _ = writeln!(out, "{pad}printf(\"%s\", \"{}\");", escape_c_str(s));
                            lines += 1;
                        }
                        IrFPart::Expr(e) => {
                            lines += emit_print_single(e, pad, var_types, fn_rets, out);
                        }
                    }
                }
            }
            other => lines += emit_print_single(other, pad, var_types, fn_rets, out),
        }
    }
    let _ = writeln!(out, "{pad}printf(\"\\n\");");
    lines + 1
}

fn emit_print_single(
    expr: &IrExpr,
    pad: &str,
    var_types: &BTreeMap<String, LoweredType>,
    fn_rets: &BTreeMap<String, LoweredType>,
    out: &mut String,
) -> usize {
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
    1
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
            if v.is_nan() {
                "NAN".to_string()
            } else if v.is_infinite() {
                if v.is_sign_positive() {
                    "INFINITY".to_string()
                } else {
                    "(-INFINITY)".to_string()
                }
            } else {
                let s = format!("{v}");
                if s.contains('.') || s.contains('e') || s.contains('E') {
                    s
                } else {
                    format!("{s}.0")
                }
            }
        }
        IrExpr::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        IrExpr::Str(s) => format!("\"{}\"", escape_c_str(s)),
        IrExpr::None => "0".to_string(),
        IrExpr::Var(n) => c_ident(n),
        IrExpr::BinOp { left, op, right } => {
            let l = emit_expr(left, var_types, fn_rets);
            let r = emit_expr(right, var_types, fn_rets);
            match op {
                BinOp::Div => format!("((double)({l}) / (double)({r}))"),
                BinOp::FloorDiv => format!("((int64_t)floor((double)({l}) / (double)({r})))"),
                BinOp::Mod => format!("((({l}) % ({r}) + ({r})) % ({r}))"),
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
            if values.is_empty() {
                return match op {
                    BoolOp::And => "true".to_string(),
                    BoolOp::Or => "false".to_string(),
                };
            }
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
                CmpOp::In | CmpOp::NotIn => {
                    return "/* unsupported in/not-in */ (0)".to_string();
                }
            };
            format!("(({l}) {sym} ({r}))")
        }
        IrExpr::Call { func, args } => {
            let rendered: Vec<String> = args
                .iter()
                .map(|a| emit_expr(a, var_types, fn_rets))
                .collect();
            format!("{}({})", c_ident(func), rendered.join(", "))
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
