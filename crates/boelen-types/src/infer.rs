//! Boundary-only type inference & auto-mutability (`F1-03`).

use std::collections::BTreeMap;

use boelen_frontend::{
    BinOp, BoelenAst, Expr, ExprKind, FunctionDef, Stmt, StmtKind, is_upper_snake_case,
};

use crate::dict_shape::{DictShape, analyze_dict_shapes};
use crate::env::{BoelenType, LocalInfo, TypeEnv};
use crate::range::{LoopRangeInfo, analyze_ranges};

/// Fully type-checked function summary.
#[derive(Debug, Clone)]
pub struct TypedFunction {
    pub name: String,
    pub params: Vec<(String, BoelenType)>,
    pub return_type: BoelenType,
    pub locals: BTreeMap<String, LocalInfo>,
    pub dict_shapes: BTreeMap<String, DictShape>,
    pub loop_ranges: BTreeMap<String, LoopRangeInfo>,
    pub is_py: bool,
}

/// Fully type-checked module summary.
#[derive(Debug, Clone)]
pub struct TypedModule {
    pub env: TypeEnv,
    pub functions: BTreeMap<String, TypedFunction>,
}

/// Infer types for every function and global in `ast`.
pub fn infer_module(ast: &BoelenAst) -> TypedModule {
    let mut env = TypeEnv::default();

    // Pass 1: collect dataclass definitions, global constants, and function signatures.
    for stmt in &ast.body {
        match &stmt.kind {
            StmtKind::ClassDef(c) => {
                let mut fields = BTreeMap::new();
                for s in &c.body {
                    if let StmtKind::AnnAssign {
                        target, ann, value, ..
                    } = &s.kind
                        && let ExprKind::Name(fname) = &target.kind
                    {
                        let ty = BoelenType::from_ann(ann);
                        let _ = value;
                        fields.insert(fname.clone(), ty);
                    }
                }
                env.dataclasses.insert(c.name.clone(), fields);
            }
            StmtKind::Assign { target, value } => {
                if let ExprKind::Name(name) = &target.kind {
                    let ty = infer_expr(value, &env, &BTreeMap::new());
                    env.globals.insert(name.clone(), ty);
                }
            }
            StmtKind::AnnAssign {
                target,
                ann,
                value: _,
            } => {
                if let ExprKind::Name(name) = &target.kind {
                    env.globals.insert(name.clone(), BoelenType::from_ann(ann));
                }
            }
            StmtKind::FunctionDef(f) => {
                let param_tys: Vec<BoelenType> = f
                    .params
                    .iter()
                    .map(|p| {
                        p.ann
                            .as_ref()
                            .map(BoelenType::from_ann)
                            .unwrap_or(BoelenType::Any)
                    })
                    .collect();
                let ret_ty = f
                    .returns
                    .as_ref()
                    .map(BoelenType::from_ann)
                    .unwrap_or(BoelenType::None);
                env.functions.insert(f.name.clone(), (param_tys, ret_ty));
            }
            _ => {}
        }
    }

    // Pass 2: infer locals, auto-mutability, dict shapes, and loop ranges per function.
    let mut functions = BTreeMap::new();
    for stmt in &ast.body {
        if let StmtKind::FunctionDef(f) = &stmt.kind {
            let tf = infer_function(f, &env);
            functions.insert(f.name.clone(), tf);
        }
    }

    TypedModule { env, functions }
}

fn infer_function(f: &FunctionDef, env: &TypeEnv) -> TypedFunction {
    let mut locals: BTreeMap<String, LocalInfo> = BTreeMap::new();
    let mut params = Vec::with_capacity(f.params.len());

    for p in &f.params {
        let ty = p
            .ann
            .as_ref()
            .map(BoelenType::from_ann)
            .unwrap_or(BoelenType::Any);
        params.push((p.name.clone(), ty.clone()));
        locals.insert(
            p.name.clone(),
            LocalInfo {
                ty,
                is_mut: false,
                is_const: false,
            },
        );
    }

    let dict_shapes = analyze_dict_shapes(f);
    let loop_ranges = analyze_ranges(f);

    infer_stmts(&f.body, env, &mut locals);

    // Upgrade dict locals to AutoStruct where proven safe.
    for (var, shape) in &dict_shapes {
        if let DictShape::AutoStruct { name, fields } = shape
            && let Some(info) = locals.get_mut(var)
        {
            info.ty = BoelenType::AutoStruct {
                name: name.clone(),
                fields: fields.clone(),
            };
        }
    }

    let return_type = f
        .returns
        .as_ref()
        .map(BoelenType::from_ann)
        .unwrap_or(BoelenType::None);

    TypedFunction {
        name: f.name.clone(),
        params,
        return_type,
        locals,
        dict_shapes,
        loop_ranges,
        is_py: f.is_py(),
    }
}

fn infer_stmts(stmts: &[Stmt], env: &TypeEnv, locals: &mut BTreeMap<String, LocalInfo>) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Assign { target, value } => {
                if let ExprKind::Name(name) = &target.kind {
                    let ty = infer_expr(value, env, locals);
                    if let Some(existing) = locals.get_mut(name) {
                        existing.ty = existing.ty.unify(&ty);
                        existing.is_mut = true;
                    } else {
                        locals.insert(
                            name.clone(),
                            LocalInfo {
                                ty,
                                is_mut: false,
                                is_const: is_upper_snake_case(name),
                            },
                        );
                    }
                }
            }
            StmtKind::AnnAssign {
                target, ann, value, ..
            } => {
                if let ExprKind::Name(name) = &target.kind {
                    let ty = BoelenType::from_ann(ann);
                    if let Some(existing) = locals.get_mut(name) {
                        existing.ty = existing.ty.unify(&ty);
                        existing.is_mut = true;
                    } else {
                        let _ = value;
                        locals.insert(
                            name.clone(),
                            LocalInfo {
                                ty,
                                is_mut: false,
                                is_const: is_upper_snake_case(name),
                            },
                        );
                    }
                }
            }
            StmtKind::AugAssign { target, .. } => {
                if let ExprKind::Name(name) = &target.kind
                    && let Some(existing) = locals.get_mut(name)
                {
                    existing.is_mut = true;
                }
            }
            StmtKind::For { target, iter, body } => {
                let iter_ty = infer_expr(iter, env, locals);
                let elem_ty = match iter_ty {
                    BoelenType::List(inner) => *inner,
                    _ => BoelenType::Int,
                };
                locals.entry(target.clone()).or_insert(LocalInfo {
                    ty: elem_ty,
                    is_mut: true,
                    is_const: false,
                });
                infer_stmts(body, env, locals);
            }
            StmtKind::If { body, orelse, .. } => {
                infer_stmts(body, env, locals);
                infer_stmts(orelse, env, locals);
            }
            StmtKind::While { body, .. } => infer_stmts(body, env, locals),
            StmtKind::Match { cases, .. } => {
                for c in cases {
                    infer_stmts(&c.body, env, locals);
                }
            }
            StmtKind::Try {
                body,
                handlers,
                finalbody,
            } => {
                infer_stmts(body, env, locals);
                for h in handlers {
                    infer_stmts(&h.body, env, locals);
                }
                infer_stmts(finalbody, env, locals);
            }
            StmtKind::With { body, .. } => infer_stmts(body, env, locals),
            _ => {}
        }
    }
}

fn infer_expr(expr: &Expr, env: &TypeEnv, locals: &BTreeMap<String, LocalInfo>) -> BoelenType {
    match &expr.kind {
        ExprKind::Int(_) | ExprKind::BigInt(_) => BoelenType::Int,
        ExprKind::Float(_) => BoelenType::Float,
        ExprKind::Bool(_) => BoelenType::Bool,
        ExprKind::Str(_) | ExprKind::FString(_) => BoelenType::Str,
        ExprKind::Bytes(_) => BoelenType::Bytes,
        ExprKind::None => BoelenType::None,
        ExprKind::Name(n) => locals
            .get(n)
            .map(|l| l.ty.clone())
            .or_else(|| env.globals.get(n).cloned())
            .unwrap_or(BoelenType::Unknown),
        ExprKind::BinOp { left, op, right } => {
            let lt = infer_expr(left, env, locals);
            let rt = infer_expr(right, env, locals);
            match op {
                BinOp::Div => BoelenType::Float,
                BinOp::FloorDiv => BoelenType::Int,
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Mod | BinOp::Pow => {
                    if lt == BoelenType::Str && rt == BoelenType::Str && *op == BinOp::Add {
                        BoelenType::Str
                    } else if lt == BoelenType::Float || rt == BoelenType::Float {
                        BoelenType::Float
                    } else {
                        BoelenType::Int
                    }
                }
                _ => BoelenType::Int,
            }
        }
        ExprKind::UnaryOp { op, operand } => match op {
            boelen_frontend::UnaryOp::Not => BoelenType::Bool,
            _ => infer_expr(operand, env, locals),
        },
        ExprKind::Compare { .. } | ExprKind::BoolOp { .. } => BoelenType::Bool,
        ExprKind::List(elts) => {
            let elem = elts
                .iter()
                .map(|e| infer_expr(e, env, locals))
                .fold(BoelenType::Unknown, |acc, t| acc.unify(&t));
            BoelenType::List(Box::new(if elem == BoelenType::Unknown {
                BoelenType::Any
            } else {
                elem
            }))
        }
        ExprKind::Dict(entries) => {
            let val = entries
                .iter()
                .map(|(_, v)| infer_expr(v, env, locals))
                .fold(BoelenType::Unknown, |acc, t| acc.unify(&t));
            BoelenType::Dict {
                key: Box::new(BoelenType::Str),
                value: Box::new(if val == BoelenType::Unknown {
                    BoelenType::Any
                } else {
                    val
                }),
            }
        }
        ExprKind::Call { func, .. } => {
            if let ExprKind::Name(name) = &func.kind {
                if let Some((_, ret)) = env.functions.get(name) {
                    return ret.clone();
                }
                if env.dataclasses.contains_key(name) {
                    return BoelenType::Dataclass(name.clone());
                }
                match name.as_str() {
                    "int" | "len" => return BoelenType::Int,
                    "float" => return BoelenType::Float,
                    "str" => return BoelenType::Str,
                    "bool" => return BoelenType::Bool,
                    _ => {}
                }
            }
            BoelenType::Any
        }
        ExprKind::Subscript { value, .. } => match infer_expr(value, env, locals) {
            BoelenType::List(inner) => *inner,
            BoelenType::Dict { value, .. } => *value,
            _ => BoelenType::Any,
        },
        ExprKind::ListComp { elt, .. } => BoelenType::List(Box::new(infer_expr(elt, env, locals))),
        ExprKind::IfExp { body, orelse, .. } => {
            infer_expr(body, env, locals).unify(&infer_expr(orelse, env, locals))
        }
        _ => BoelenType::Any,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_frontend::parse_module;

    #[test]
    fn infers_calc_total_without_local_annotations() {
        let src = r#"
TAX_RATE = 0.11

def calc_total(price: float, qty: int, discount_pct: float) -> float:
    subtotal = price * qty
    discount = subtotal * (discount_pct / 100.0)
    return (subtotal - discount) * (1.0 + TAX_RATE)
"#;
        let ast = parse_module(src, "checkout.py").expect("parse");
        let typed = infer_module(&ast);
        let f = &typed.functions["calc_total"];
        assert_eq!(f.locals["subtotal"].ty, BoelenType::Float);
        assert_eq!(f.locals["discount"].ty, BoelenType::Float);
        assert!(!f.locals["subtotal"].is_mut);
        assert!(!f.locals["discount"].is_mut);
        assert_eq!(typed.env.globals["TAX_RATE"], BoelenType::Float);
    }
}
