//! Unified Shape Struct analyzer for `dict` (`F1-04`).
//!
//! If a `dict` is only created/accessed/mutated with literal string keys, it is lowered
//! into an `AutoStruct` (fields added conditionally become `optional: true`).
//! A single dynamic key access or `del` demotes it cleanly to `HashMap<Str, T>`.

use std::collections::{BTreeMap, BTreeSet};

use boelen_frontend::{Expr, ExprKind, FunctionDef, Stmt, StmtKind};

use crate::env::{BoelenType, StructField};

/// Shape classification for a `dict` binding inside a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictShape {
    /// Fixed literal string keys -> `#[repr(C)] struct`.
    AutoStruct {
        name: String,
        fields: BTreeMap<String, StructField>,
    },
    /// Fallback dynamic `HashMap<Str, T>`.
    HashMap { value_ty: BoelenType },
}

/// Analyze all `dict` bindings in `func` and return their [`DictShape`].
pub fn analyze_dict_shapes(func: &FunctionDef) -> BTreeMap<String, DictShape> {
    let mut trackers: BTreeMap<String, Tracker> = BTreeMap::new();
    walk_stmts(&func.body, false, &mut trackers);

    let mut out = BTreeMap::new();
    for (var, tr) in trackers {
        if tr.is_dynamic {
            let val_ty = tr
                .fields
                .values()
                .fold(BoelenType::Unknown, |acc, f| acc.unify(&f.ty));
            out.insert(
                var,
                DictShape::HashMap {
                    value_ty: if val_ty == BoelenType::Unknown {
                        BoelenType::Any
                    } else {
                        val_ty
                    },
                },
            );
        } else {
            let name = format!("{}_{}_shape", func.name, var);
            out.insert(
                var,
                DictShape::AutoStruct {
                    name,
                    fields: tr.fields,
                },
            );
        }
    }
    out
}

#[derive(Debug, Default)]
struct Tracker {
    fields: BTreeMap<String, StructField>,
    unconditional_keys: BTreeSet<String>,
    is_dynamic: bool,
}

fn infer_literal_type(expr: &Expr) -> BoelenType {
    match &expr.kind {
        ExprKind::Int(_) | ExprKind::BigInt(_) => BoelenType::Int,
        ExprKind::Float(_) => BoelenType::Float,
        ExprKind::Bool(_) => BoelenType::Bool,
        ExprKind::Str(_) | ExprKind::FString(_) => BoelenType::Str,
        ExprKind::Bytes(_) => BoelenType::Bytes,
        ExprKind::None => BoelenType::None,
        _ => BoelenType::Any,
    }
}

fn walk_stmts(stmts: &[Stmt], conditional: bool, trackers: &mut BTreeMap<String, Tracker>) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Assign { target, value } => {
                if let ExprKind::Name(var) = &target.kind
                    && let ExprKind::Dict(entries) = &value.kind
                {
                    let tr = trackers.entry(var.clone()).or_default();
                    for (k, v) in entries {
                        match k {
                            Some(ke) => match &ke.kind {
                                ExprKind::Str(key_str) => {
                                    let vty = infer_literal_type(v);
                                    let entry =
                                        tr.fields.entry(key_str.clone()).or_insert(StructField {
                                            ty: vty.clone(),
                                            optional: conditional,
                                        });
                                    entry.ty = entry.ty.unify(&vty);
                                    if !conditional {
                                        tr.unconditional_keys.insert(key_str.clone());
                                        entry.optional = false;
                                    }
                                }
                                _ => tr.is_dynamic = true,
                            },
                            None => tr.is_dynamic = true,
                        }
                    }
                } else if let ExprKind::Subscript { value: obj, index } = &target.kind
                    && let ExprKind::Name(var) = &obj.kind
                    && let Some(tr) = trackers.get_mut(var)
                {
                    match &index.kind {
                        ExprKind::Str(key_str) => {
                            let vty = infer_literal_type(value);
                            if let Some(existing) = tr.fields.get_mut(key_str) {
                                existing.ty = existing.ty.unify(&vty);
                            } else {
                                let is_opt =
                                    conditional && !tr.unconditional_keys.contains(key_str);
                                tr.fields.insert(
                                    key_str.clone(),
                                    StructField {
                                        ty: vty,
                                        optional: is_opt,
                                    },
                                );
                                if !conditional {
                                    tr.unconditional_keys.insert(key_str.clone());
                                }
                            }
                        }
                        _ => tr.is_dynamic = true,
                    }
                }
                walk_expr(value, trackers);
            }
            StmtKind::Delete { target } => {
                if let ExprKind::Subscript { value: obj, .. } = &target.kind
                    && let ExprKind::Name(var) = &obj.kind
                    && let Some(tr) = trackers.get_mut(var)
                {
                    tr.is_dynamic = true;
                }
            }
            StmtKind::If { test, body, orelse } => {
                walk_expr(test, trackers);
                walk_stmts(body, true, trackers);
                walk_stmts(orelse, true, trackers);
            }
            StmtKind::For { iter, body, .. } => {
                walk_expr(iter, trackers);
                walk_stmts(body, true, trackers);
            }
            StmtKind::While { test, body } => {
                walk_expr(test, trackers);
                walk_stmts(body, true, trackers);
            }
            StmtKind::Match { subject, cases } => {
                walk_expr(subject, trackers);
                for c in cases {
                    walk_stmts(&c.body, true, trackers);
                }
            }
            StmtKind::Try {
                body,
                handlers,
                finalbody,
            } => {
                walk_stmts(body, true, trackers);
                for h in handlers {
                    walk_stmts(&h.body, true, trackers);
                }
                walk_stmts(finalbody, conditional, trackers);
            }
            StmtKind::Return { value: Some(v) } | StmtKind::Expr(v) => walk_expr(v, trackers),
            _ => {}
        }
    }
}

fn walk_expr(expr: &Expr, trackers: &mut BTreeMap<String, Tracker>) {
    match &expr.kind {
        ExprKind::Subscript { value: obj, index } => {
            if let ExprKind::Name(var) = &obj.kind
                && let Some(tr) = trackers.get_mut(var)
                && !matches!(&index.kind, ExprKind::Str(_))
            {
                tr.is_dynamic = true;
            }
            walk_expr(obj, trackers);
            walk_expr(index, trackers);
        }
        ExprKind::BinOp { left, right, .. } => {
            walk_expr(left, trackers);
            walk_expr(right, trackers);
        }
        ExprKind::Call { func, args, kwargs } => {
            walk_expr(func, trackers);
            for a in args {
                walk_expr(a, trackers);
            }
            for (_, v) in kwargs {
                walk_expr(v, trackers);
            }
        }
        ExprKind::FString(parts) => {
            for p in parts {
                if let boelen_frontend::FStringPart::Expr(e) = p {
                    walk_expr(e, trackers);
                }
            }
        }
        ExprKind::UnaryOp { operand, .. } => walk_expr(operand, trackers),
        ExprKind::BoolOp { values, .. } => {
            for v in values {
                walk_expr(v, trackers);
            }
        }
        ExprKind::Compare {
            left, comparators, ..
        } => {
            walk_expr(left, trackers);
            for c in comparators {
                walk_expr(c, trackers);
            }
        }
        ExprKind::List(elts) | ExprKind::Tuple(elts) => {
            for e in elts {
                walk_expr(e, trackers);
            }
        }
        ExprKind::Dict(entries) => {
            for (k, v) in entries {
                if let Some(ke) = k {
                    walk_expr(ke, trackers);
                }
                walk_expr(v, trackers);
            }
        }
        ExprKind::Attribute { value, .. } => walk_expr(value, trackers),
        ExprKind::ListComp { elt, iter, ifs, .. } => {
            walk_expr(elt, trackers);
            walk_expr(iter, trackers);
            for cond in ifs {
                walk_expr(cond, trackers);
            }
        }
        ExprKind::IfExp { test, body, orelse } => {
            walk_expr(test, trackers);
            walk_expr(body, trackers);
            walk_expr(orelse, trackers);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_frontend::{StmtKind, parse_module};

    fn first_fn(src: &str) -> FunctionDef {
        let ast = parse_module(src, "dict.py").expect("parse");
        match ast.body.into_iter().next().expect("stmt").kind {
            StmtKind::FunctionDef(f) => f,
            _ => panic!("expected fn"),
        }
    }

    #[test]
    fn literal_dict_becomes_auto_struct_with_optional_conditional_field() {
        let f = first_fn(
            r#"
def make_user(is_admin: bool):
    user = {"name": "ali", "age": 20}
    if is_admin:
        user["role"] = "admin"
    return user
"#,
        );
        let shapes = analyze_dict_shapes(&f);
        let DictShape::AutoStruct { fields, .. } = &shapes["user"] else {
            panic!("expected AutoStruct");
        };
        assert!(!fields["name"].optional);
        assert!(!fields["age"].optional);
        assert!(fields["role"].optional);
    }

    #[test]
    fn dynamic_key_or_delete_falls_back_to_hashmap() {
        let f = first_fn(
            r#"
def dyn_dict(k: str):
    d = {"a": 1}
    return d[k]
"#,
        );
        let shapes = analyze_dict_shapes(&f);
        assert!(matches!(shapes["d"], DictShape::HashMap { .. }));

        let f_del = first_fn(
            r#"
def del_dict():
    d = {"a": 1, "b": 2}
    del d["a"]
    return d
"#,
        );
        let shapes_del = analyze_dict_shapes(&f_del);
        assert!(matches!(shapes_del["d"], DictShape::HashMap { .. }));
    }
}
