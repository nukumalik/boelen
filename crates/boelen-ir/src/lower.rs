//! Lower `BoelenAst` + `TypedModule` -> [`IrModule`].

use std::collections::{BTreeMap, HashSet};

use boelen_frontend::{
    BoelenAst, CmpOp, Expr, ExprKind, FStringPart, FunctionDef, Stmt, StmtKind, is_upper_snake_case,
};
use boelen_types::{DictShape, LoweredType, TypedModule, lower_type};

use crate::ir::{
    IrExpr, IrFPart, IrFunction, IrGlobalConst, IrModule, IrStmt, IrStmtKind, IrStruct,
};

/// Lower a parsed and type-inferred module into [`IrModule`].
pub fn lower_module(ast: &BoelenAst, typed: &TypedModule) -> IrModule {
    let mut globals = Vec::new();
    let mut structs = Vec::new();
    let mut functions = Vec::new();
    let mut top_level = Vec::new();
    let mut declared_top = HashSet::new();

    // Dataclasses -> IrStruct
    for (name, fields) in &typed.env.dataclasses {
        let ir_fields = fields
            .iter()
            .map(|(k, v)| (k.clone(), (lower_type(v), false)))
            .collect();
        structs.push(IrStruct {
            name: name.clone(),
            fields: ir_fields,
        });
    }

    // AutoStruct dict shapes -> IrStruct
    for tf in typed.functions.values() {
        for shape in tf.dict_shapes.values() {
            if let DictShape::AutoStruct { name, fields } = shape {
                let ir_fields = fields
                    .iter()
                    .map(|(k, f)| (k.clone(), (lower_type(&f.ty), f.optional)))
                    .collect();
                structs.push(IrStruct {
                    name: name.clone(),
                    fields: ir_fields,
                });
            }
        }
    }

    for stmt in &ast.body {
        match &stmt.kind {
            StmtKind::AnnAssign {
                target,
                value: Some(value),
                ..
            } => {
                if let ExprKind::Name(name) = &target.kind
                    && is_upper_snake_case(name)
                {
                    let ty = typed
                        .env
                        .globals
                        .get(name)
                        .map(lower_type)
                        .unwrap_or(LoweredType::AnyVal);
                    globals.push(IrGlobalConst {
                        name: name.clone(),
                        ty,
                        value: lower_expr(value),
                        line: stmt.span.line,
                    });
                    continue;
                }
                top_level.push(lower_stmt(stmt, &mut declared_top, &BTreeMap::new()));
            }
            StmtKind::Assign { target, value } => {
                if let ExprKind::Name(name) = &target.kind
                    && is_upper_snake_case(name)
                {
                    let ty = typed
                        .env
                        .globals
                        .get(name)
                        .map(lower_type)
                        .unwrap_or(LoweredType::AnyVal);
                    globals.push(IrGlobalConst {
                        name: name.clone(),
                        ty,
                        value: lower_expr(value),
                        line: stmt.span.line,
                    });
                    continue;
                }
                top_level.push(lower_stmt(stmt, &mut declared_top, &BTreeMap::new()));
            }
            StmtKind::FunctionDef(f) => {
                if let Some(tf) = typed.functions.get(&f.name) {
                    functions.push(lower_fn(f, tf, stmt.span.line));
                }
            }
            StmtKind::Import { .. }
            | StmtKind::ImportFrom { .. }
            | StmtKind::ClassDef(_)
            | StmtKind::Pass => {}
            StmtKind::If { test, body, .. } if is_main_guard(test) => {
                for s in body {
                    top_level.push(lower_stmt(s, &mut declared_top, &BTreeMap::new()));
                }
            }
            _ => {
                top_level.push(lower_stmt(stmt, &mut declared_top, &BTreeMap::new()));
            }
        }
    }

    IrModule {
        file: ast.file.clone(),
        globals,
        structs,
        functions,
        top_level,
    }
}

fn is_main_guard(expr: &Expr) -> bool {
    if let ExprKind::Compare {
        left,
        ops,
        comparators,
    } = &expr.kind
        && ops.as_slice() == [CmpOp::Eq]
        && let ExprKind::Name(n) = &left.kind
        && n == "__name__"
        && let Some(first) = comparators.first()
        && let ExprKind::Str(s) = &first.kind
    {
        return s == "__main__";
    }
    false
}

fn lower_fn(f: &FunctionDef, tf: &boelen_types::TypedFunction, line: usize) -> IrFunction {
    let params: Vec<(String, LoweredType)> = tf
        .params
        .iter()
        .map(|(n, t)| (n.clone(), lower_type(t)))
        .collect();
    let mut locals: BTreeMap<String, (LoweredType, bool)> = BTreeMap::new();
    let mut declared: HashSet<String> = params.iter().map(|(n, _)| n.clone()).collect();
    for (name, info) in &tf.locals {
        if !declared.contains(name) {
            locals.insert(name.clone(), (lower_type(&info.ty), info.is_mut));
        }
    }
    let loop_overflow_checks: BTreeMap<String, bool> = tf
        .loop_ranges
        .iter()
        .map(|(k, v)| (k.clone(), v.overflow_check))
        .collect();

    let body = f
        .body
        .iter()
        .map(|s| lower_stmt(s, &mut declared, &loop_overflow_checks))
        .collect();

    IrFunction {
        name: f.name.clone(),
        params,
        return_type: lower_type(&tf.return_type),
        locals,
        loop_overflow_checks,
        is_py: tf.is_py,
        line,
        body,
    }
}

fn lower_stmt(
    stmt: &Stmt,
    declared: &mut HashSet<String>,
    loop_overflow_checks: &BTreeMap<String, bool>,
) -> IrStmt {
    let line = stmt.span.line;
    let kind = match &stmt.kind {
        StmtKind::Assign { target, value } => match &target.kind {
            ExprKind::Name(name) => {
                let is_decl = declared.insert(name.clone());
                IrStmtKind::Assign {
                    target: name.clone(),
                    value: lower_expr(value),
                    is_decl,
                }
            }
            ExprKind::Subscript { value: obj, index } => {
                if let ExprKind::Name(obj_name) = &obj.kind {
                    if let ExprKind::Str(field) = &index.kind {
                        IrStmtKind::SetField {
                            object: obj_name.clone(),
                            field: field.clone(),
                            value: lower_expr(value),
                        }
                    } else {
                        IrStmtKind::SetIndex {
                            object: obj_name.clone(),
                            index: lower_expr(index),
                            value: lower_expr(value),
                        }
                    }
                } else {
                    IrStmtKind::Pass
                }
            }
            ExprKind::Attribute { value: obj, attr } => {
                if let ExprKind::Name(obj_name) = &obj.kind {
                    IrStmtKind::SetField {
                        object: obj_name.clone(),
                        field: attr.clone(),
                        value: lower_expr(value),
                    }
                } else {
                    IrStmtKind::Pass
                }
            }
            _ => IrStmtKind::Pass,
        },
        StmtKind::AnnAssign {
            target,
            value: Some(value),
            ..
        } => {
            if let ExprKind::Name(name) = &target.kind {
                let is_decl = declared.insert(name.clone());
                IrStmtKind::Assign {
                    target: name.clone(),
                    value: lower_expr(value),
                    is_decl,
                }
            } else {
                IrStmtKind::Pass
            }
        }
        StmtKind::AugAssign { target, op, value } => {
            if let ExprKind::Name(name) = &target.kind {
                IrStmtKind::AugAssign {
                    target: name.clone(),
                    op: *op,
                    value: lower_expr(value),
                }
            } else {
                IrStmtKind::Pass
            }
        }
        StmtKind::Return { value } => IrStmtKind::Return(value.as_ref().map(lower_expr)),
        StmtKind::If { test, body, orelse } => {
            let mut body_scope = declared.clone();
            let mut else_scope = declared.clone();
            IrStmtKind::If {
                test: lower_expr(test),
                body: body
                    .iter()
                    .map(|s| lower_stmt(s, &mut body_scope, loop_overflow_checks))
                    .collect(),
                orelse: orelse
                    .iter()
                    .map(|s| lower_stmt(s, &mut else_scope, loop_overflow_checks))
                    .collect(),
            }
        }
        StmtKind::For { target, iter, body } => {
            let mut body_scope = declared.clone();
            body_scope.insert(target.clone());
            if let ExprKind::Call { func, args, .. } = &iter.kind
                && let ExprKind::Name(fname) = &func.kind
                && fname == "range"
            {
                let (start, stop, step) = match args.as_slice() {
                    [hi] => (IrExpr::Int(0), lower_expr(hi), IrExpr::Int(1)),
                    [lo, hi] => (lower_expr(lo), lower_expr(hi), IrExpr::Int(1)),
                    [lo, hi, st] => (lower_expr(lo), lower_expr(hi), lower_expr(st)),
                    _ => (IrExpr::Int(0), IrExpr::Int(0), IrExpr::Int(1)),
                };
                let overflow_check = loop_overflow_checks.get(target).copied().unwrap_or(true);
                IrStmtKind::ForRange {
                    var: target.clone(),
                    start,
                    stop,
                    step,
                    overflow_check,
                    body: body
                        .iter()
                        .map(|s| lower_stmt(s, &mut body_scope, loop_overflow_checks))
                        .collect(),
                }
            } else {
                IrStmtKind::ForEach {
                    var: target.clone(),
                    iter: lower_expr(iter),
                    body: body
                        .iter()
                        .map(|s| lower_stmt(s, &mut body_scope, loop_overflow_checks))
                        .collect(),
                }
            }
        }
        StmtKind::While { test, body } => {
            let mut body_scope = declared.clone();
            IrStmtKind::While {
                test: lower_expr(test),
                body: body
                    .iter()
                    .map(|s| lower_stmt(s, &mut body_scope, loop_overflow_checks))
                    .collect(),
            }
        }
        StmtKind::Match { subject, cases } => IrStmtKind::Match {
            subject: lower_expr(subject),
            cases: cases
                .iter()
                .map(|c| {
                    let mut case_scope = declared.clone();
                    (
                        c.pattern.clone(),
                        c.body
                            .iter()
                            .map(|s| lower_stmt(s, &mut case_scope, loop_overflow_checks))
                            .collect(),
                    )
                })
                .collect(),
        },
        StmtKind::Try {
            body,
            handlers,
            finalbody,
        } => {
            let mut try_scope = declared.clone();
            let mut h_scope = declared.clone();
            let mut f_scope = declared.clone();
            IrStmtKind::Try {
                body: body
                    .iter()
                    .map(|s| lower_stmt(s, &mut try_scope, loop_overflow_checks))
                    .collect(),
                handler: handlers
                    .first()
                    .map(|h| {
                        h.body
                            .iter()
                            .map(|s| lower_stmt(s, &mut h_scope, loop_overflow_checks))
                            .collect()
                    })
                    .unwrap_or_default(),
                finalbody: finalbody
                    .iter()
                    .map(|s| lower_stmt(s, &mut f_scope, loop_overflow_checks))
                    .collect(),
            }
        }
        StmtKind::With { items, body } => {
            let mut with_scope = declared.clone();
            let (var, context) = match items.first() {
                Some(it) => {
                    if let Some(v) = &it.optional_var {
                        with_scope.insert(v.clone());
                    }
                    (it.optional_var.clone(), lower_expr(&it.context_expr))
                }
                None => (None, IrExpr::None),
            };
            IrStmtKind::With {
                var,
                context,
                body: body
                    .iter()
                    .map(|s| lower_stmt(s, &mut with_scope, loop_overflow_checks))
                    .collect(),
            }
        }
        StmtKind::Expr(e) => IrStmtKind::Expr(lower_expr(e)),
        StmtKind::Raise { value } => IrStmtKind::Raise(value.as_ref().map(lower_expr)),
        StmtKind::Break => IrStmtKind::Break,
        StmtKind::Continue => IrStmtKind::Continue,
        _ => IrStmtKind::Pass,
    };
    IrStmt { line, kind }
}

fn lower_expr(expr: &Expr) -> IrExpr {
    match &expr.kind {
        ExprKind::Int(v) => IrExpr::Int(*v),
        ExprKind::BigInt(s) => IrExpr::Int(s.parse::<i64>().unwrap_or(i64::MAX)),
        ExprKind::Float(v) => IrExpr::Float(*v),
        ExprKind::Bool(b) => IrExpr::Bool(*b),
        ExprKind::Str(s) => IrExpr::Str(s.clone()),
        ExprKind::None => IrExpr::None,
        ExprKind::Name(n) => IrExpr::Var(n.clone()),
        ExprKind::BinOp { left, op, right } => IrExpr::BinOp {
            left: Box::new(lower_expr(left)),
            op: *op,
            right: Box::new(lower_expr(right)),
        },
        ExprKind::UnaryOp { op, operand } => IrExpr::UnaryOp {
            op: *op,
            operand: Box::new(lower_expr(operand)),
        },
        ExprKind::BoolOp { op, values } => IrExpr::BoolOp {
            op: *op,
            values: values.iter().map(lower_expr).collect(),
        },
        ExprKind::Compare {
            left,
            ops,
            comparators,
        } => {
            if let (Some(op), Some(right)) = (ops.first(), comparators.first()) {
                IrExpr::Compare {
                    left: Box::new(lower_expr(left)),
                    op: *op,
                    right: Box::new(lower_expr(right)),
                }
            } else {
                IrExpr::Bool(false)
            }
        }
        ExprKind::Call { func, args, .. } => match &func.kind {
            ExprKind::Name(name) => IrExpr::Call {
                func: name.clone(),
                args: args.iter().map(lower_expr).collect(),
            },
            ExprKind::Attribute { value, attr } => IrExpr::MethodCall {
                object: Box::new(lower_expr(value)),
                method: attr.clone(),
                args: args.iter().map(lower_expr).collect(),
            },
            _ => IrExpr::None,
        },
        ExprKind::Attribute { value, attr } => IrExpr::Field {
            object: Box::new(lower_expr(value)),
            field: attr.clone(),
        },
        ExprKind::Subscript { value, index } => IrExpr::Index {
            object: Box::new(lower_expr(value)),
            index: Box::new(lower_expr(index)),
        },
        ExprKind::List(elts) => IrExpr::List(elts.iter().map(lower_expr).collect()),
        ExprKind::Dict(entries) => IrExpr::Dict(
            entries
                .iter()
                .filter_map(|(k, v)| k.as_ref().map(|ke| (lower_expr(ke), lower_expr(v))))
                .collect(),
        ),
        ExprKind::FString(parts) => IrExpr::FString(
            parts
                .iter()
                .map(|p| match p {
                    FStringPart::Literal(s) => IrFPart::Literal(s.clone()),
                    FStringPart::Expr(e) => IrFPart::Expr(Box::new(lower_expr(e))),
                })
                .collect(),
        ),
        ExprKind::IfExp { test, body, orelse } => IrExpr::IfExp {
            test: Box::new(lower_expr(test)),
            body: Box::new(lower_expr(body)),
            orelse: Box::new(lower_expr(orelse)),
        },
        _ => IrExpr::None,
    }
}
