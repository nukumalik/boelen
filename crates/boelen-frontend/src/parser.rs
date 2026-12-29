//! Pythonic source parser backed by `rustpython-parser` -> [`BoelenAst`].

use rustpython_parser::ast::{self, Ranged};
use rustpython_parser::{Mode, parse};
use thiserror::Error;

use crate::ast::{
    BinOp, BoelenAst, BoolOp, ClassDef, CmpOp, Decorator, ExceptHandler, Expr, ExprKind,
    FStringPart, FunctionDef, MatchCase, Param, Pattern, Span, Stmt, StmtKind, TypeAnn, UnaryOp,
    WithItem,
};

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("{file}:{line}:{col} error[E000]: syntax error: {message}")]
    Syntax {
        file: String,
        line: usize,
        col: usize,
        message: String,
    },
    #[error("{file}:{line}:{col} error[E010]: unsupported construct: {message}")]
    Unsupported {
        file: String,
        line: usize,
        col: usize,
        message: String,
    },
}

struct LineIndex {
    line_starts: Vec<usize>,
}

impl LineIndex {
    fn new(src: &str) -> Self {
        let mut starts = vec![0];
        for (idx, b) in src.bytes().enumerate() {
            if b == b'\n' {
                starts.push(idx + 1);
            }
        }
        Self {
            line_starts: starts,
        }
    }

    fn span(&self, file: &str, offset: usize) -> Span {
        let line_idx = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let col = offset.saturating_sub(self.line_starts[line_idx]) + 1;
        Span::new(file, line_idx + 1, col)
    }
}

/// Parse a Pythonic Boelen source module into [`BoelenAst`].
pub fn parse_module(source: &str, file: &str) -> Result<BoelenAst, ParseError> {
    let lines = LineIndex::new(source);
    let parsed = parse(source, Mode::Module, file).map_err(|err| {
        let span = lines.span(file, err.offset.to_usize());
        ParseError::Syntax {
            file: span.file,
            line: span.line,
            col: span.col,
            message: err.error.to_string(),
        }
    })?;

    let ast::Mod::Module(module) = parsed else {
        return Err(ParseError::Unsupported {
            file: file.to_string(),
            line: 1,
            col: 1,
            message: "expected module".to_string(),
        });
    };

    let mut body = Vec::with_capacity(module.body.len());
    for stmt in module.body {
        body.push(convert_stmt(stmt, file, &lines)?);
    }

    Ok(BoelenAst {
        file: file.to_string(),
        body,
    })
}

fn unsupported(span: &Span, msg: impl Into<String>) -> ParseError {
    ParseError::Unsupported {
        file: span.file.clone(),
        line: span.line,
        col: span.col,
        message: msg.into(),
    }
}

fn convert_stmt(stmt: ast::Stmt, file: &str, lines: &LineIndex) -> Result<Stmt, ParseError> {
    let span = lines.span(file, stmt.range().start().to_usize());
    let kind = match stmt {
        ast::Stmt::Import(s) => StmtKind::Import {
            names: s
                .names
                .into_iter()
                .map(|a| (a.name.to_string(), a.asname.map(|n| n.to_string())))
                .collect(),
        },
        ast::Stmt::ImportFrom(s) => StmtKind::ImportFrom {
            module: s.module.map(|m| m.to_string()),
            names: s
                .names
                .into_iter()
                .map(|a| (a.name.to_string(), a.asname.map(|n| n.to_string())))
                .collect(),
        },
        ast::Stmt::FunctionDef(f) => StmtKind::FunctionDef(convert_fn(
            f.name.to_string(),
            *f.args,
            f.returns,
            f.decorator_list,
            false,
            f.body,
            file,
            lines,
        )?),
        ast::Stmt::AsyncFunctionDef(f) => StmtKind::FunctionDef(convert_fn(
            f.name.to_string(),
            *f.args,
            f.returns,
            f.decorator_list,
            true,
            f.body,
            file,
            lines,
        )?),
        ast::Stmt::ClassDef(c) => {
            let bases = c
                .bases
                .into_iter()
                .filter_map(|b| match b {
                    ast::Expr::Name(n) => Some(n.id.to_string()),
                    _ => None,
                })
                .collect();
            let decorators = convert_decorators(c.decorator_list, file, lines)?;
            let body = c
                .body
                .into_iter()
                .map(|s| convert_stmt(s, file, lines))
                .collect::<Result<Vec<_>, _>>()?;
            StmtKind::ClassDef(ClassDef {
                name: c.name.to_string(),
                bases,
                decorators,
                body,
            })
        }
        ast::Stmt::Assign(a) => {
            let target = a
                .targets
                .into_iter()
                .next()
                .ok_or_else(|| unsupported(&span, "empty assignment target"))?;
            StmtKind::Assign {
                target: convert_expr(target, file, lines)?,
                value: convert_expr(*a.value, file, lines)?,
            }
        }
        ast::Stmt::AnnAssign(a) => StmtKind::AnnAssign {
            target: convert_expr(*a.target, file, lines)?,
            ann: convert_type_ann(*a.annotation, &span)?,
            value: a.value.map(|v| convert_expr(*v, file, lines)).transpose()?,
        },
        ast::Stmt::AugAssign(a) => StmtKind::AugAssign {
            target: convert_expr(*a.target, file, lines)?,
            op: convert_binop(a.op),
            value: convert_expr(*a.value, file, lines)?,
        },
        ast::Stmt::Delete(d) => {
            let target = d
                .targets
                .into_iter()
                .next()
                .ok_or_else(|| unsupported(&span, "empty delete target"))?;
            StmtKind::Delete {
                target: convert_expr(target, file, lines)?,
            }
        }
        ast::Stmt::Return(r) => StmtKind::Return {
            value: r.value.map(|v| convert_expr(*v, file, lines)).transpose()?,
        },
        ast::Stmt::If(s) => StmtKind::If {
            test: convert_expr(*s.test, file, lines)?,
            body: s
                .body
                .into_iter()
                .map(|st| convert_stmt(st, file, lines))
                .collect::<Result<Vec<_>, _>>()?,
            orelse: s
                .orelse
                .into_iter()
                .map(|st| convert_stmt(st, file, lines))
                .collect::<Result<Vec<_>, _>>()?,
        },
        ast::Stmt::For(s) => {
            let target = match *s.target {
                ast::Expr::Name(n) => n.id.to_string(),
                _ => {
                    return Err(unsupported(
                        &span,
                        "only simple identifier for-loop targets",
                    ));
                }
            };
            StmtKind::For {
                target,
                iter: convert_expr(*s.iter, file, lines)?,
                body: s
                    .body
                    .into_iter()
                    .map(|st| convert_stmt(st, file, lines))
                    .collect::<Result<Vec<_>, _>>()?,
            }
        }
        ast::Stmt::While(s) => StmtKind::While {
            test: convert_expr(*s.test, file, lines)?,
            body: s
                .body
                .into_iter()
                .map(|st| convert_stmt(st, file, lines))
                .collect::<Result<Vec<_>, _>>()?,
        },
        ast::Stmt::Match(m) => {
            let subject = convert_expr(*m.subject, file, lines)?;
            let mut cases = Vec::with_capacity(m.cases.len());
            for c in m.cases {
                let pattern = convert_pattern(c.pattern, &span)?;
                let body = c
                    .body
                    .into_iter()
                    .map(|st| convert_stmt(st, file, lines))
                    .collect::<Result<Vec<_>, _>>()?;
                cases.push(MatchCase { pattern, body });
            }
            StmtKind::Match { subject, cases }
        }
        ast::Stmt::Try(t) => {
            let body = t
                .body
                .into_iter()
                .map(|st| convert_stmt(st, file, lines))
                .collect::<Result<Vec<_>, _>>()?;
            let mut handlers = Vec::with_capacity(t.handlers.len());
            for h in t.handlers {
                let ast::ExceptHandler::ExceptHandler(eh) = h;
                let exc_type = eh.type_.map(|e| match *e {
                    ast::Expr::Name(n) => n.id.to_string(),
                    _ => "Exception".to_string(),
                });
                let hbody = eh
                    .body
                    .into_iter()
                    .map(|st| convert_stmt(st, file, lines))
                    .collect::<Result<Vec<_>, _>>()?;
                handlers.push(ExceptHandler {
                    exc_type,
                    name: eh.name.map(|n| n.to_string()),
                    body: hbody,
                });
            }
            let finalbody = t
                .finalbody
                .into_iter()
                .map(|st| convert_stmt(st, file, lines))
                .collect::<Result<Vec<_>, _>>()?;
            StmtKind::Try {
                body,
                handlers,
                finalbody,
            }
        }
        ast::Stmt::Raise(r) => StmtKind::Raise {
            value: r.exc.map(|e| convert_expr(*e, file, lines)).transpose()?,
        },
        ast::Stmt::With(w) => {
            let mut items = Vec::with_capacity(w.items.len());
            for item in w.items {
                let optional_var = item.optional_vars.and_then(|v| match *v {
                    ast::Expr::Name(n) => Some(n.id.to_string()),
                    _ => None,
                });
                items.push(WithItem {
                    context_expr: convert_expr(item.context_expr, file, lines)?,
                    optional_var,
                });
            }
            let body = w
                .body
                .into_iter()
                .map(|st| convert_stmt(st, file, lines))
                .collect::<Result<Vec<_>, _>>()?;
            StmtKind::With { items, body }
        }
        ast::Stmt::Expr(e) => StmtKind::Expr(convert_expr(*e.value, file, lines)?),
        ast::Stmt::Break(_) => StmtKind::Break,
        ast::Stmt::Continue(_) => StmtKind::Continue,
        ast::Stmt::Pass(_) => StmtKind::Pass,
        other => {
            return Err(unsupported(
                &span,
                format!("statement kind not yet supported: {:?}", other),
            ));
        }
    };
    Ok(Stmt { span, kind })
}

#[allow(clippy::too_many_arguments)]
fn convert_fn(
    name: String,
    args: ast::Arguments,
    returns: Option<Box<ast::Expr>>,
    decorator_list: Vec<ast::Expr>,
    is_async: bool,
    body: Vec<ast::Stmt>,
    file: &str,
    lines: &LineIndex,
) -> Result<FunctionDef, ParseError> {
    let decorators = convert_decorators(decorator_list, file, lines)?;
    let mut params = Vec::new();
    for arg_with_def in args.args {
        let span = lines.span(file, arg_with_def.def.range().start().to_usize());
        let ann = arg_with_def
            .def
            .annotation
            .map(|a| convert_type_ann(*a, &span))
            .transpose()?;
        let default = arg_with_def
            .default
            .map(|d| convert_expr(*d, file, lines))
            .transpose()?;
        params.push(Param {
            name: arg_with_def.def.arg.to_string(),
            ann,
            default,
        });
    }
    let ret_span = Span::new(file, 1, 1);
    let returns = returns
        .map(|r| convert_type_ann(*r, &ret_span))
        .transpose()?;
    let body = body
        .into_iter()
        .map(|s| convert_stmt(s, file, lines))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(FunctionDef {
        name,
        params,
        returns,
        decorators,
        is_async,
        body,
    })
}

fn convert_decorators(
    decs: Vec<ast::Expr>,
    file: &str,
    lines: &LineIndex,
) -> Result<Vec<Decorator>, ParseError> {
    let mut out = Vec::with_capacity(decs.len());
    for dec in decs {
        match dec {
            ast::Expr::Name(n) => out.push(Decorator {
                name: n.id.to_string(),
                args: Vec::new(),
                kwargs: Vec::new(),
            }),
            ast::Expr::Call(c) => {
                let name = match *c.func {
                    ast::Expr::Name(n) => n.id.to_string(),
                    ast::Expr::Attribute(a) => a.attr.to_string(),
                    _ => "unknown".to_string(),
                };
                let args = c
                    .args
                    .into_iter()
                    .map(|e| convert_expr(e, file, lines))
                    .collect::<Result<Vec<_>, _>>()?;
                let kwargs = c
                    .keywords
                    .into_iter()
                    .filter_map(|kw| {
                        let k = kw.arg?.to_string();
                        convert_expr(kw.value, file, lines).ok().map(|v| (k, v))
                    })
                    .collect();
                out.push(Decorator { name, args, kwargs });
            }
            ast::Expr::Attribute(a) => out.push(Decorator {
                name: a.attr.to_string(),
                args: Vec::new(),
                kwargs: Vec::new(),
            }),
            _ => {}
        }
    }
    Ok(out)
}

fn convert_pattern(pat: ast::Pattern, span: &Span) -> Result<Pattern, ParseError> {
    match pat {
        ast::Pattern::MatchAs(ma) if ma.pattern.is_none() => Ok(Pattern::Wildcard),
        ast::Pattern::MatchSingleton(s) => match s.value {
            ast::Constant::Bool(b) => Ok(Pattern::Bool(b)),
            ast::Constant::None => Ok(Pattern::None),
            _ => Ok(Pattern::Wildcard),
        },
        ast::Pattern::MatchValue(mv) => match *mv.value {
            ast::Expr::Constant(c) => match c.value {
                ast::Constant::Int(i) => {
                    let s = i.to_string();
                    Ok(Pattern::Int(s.parse::<i64>().unwrap_or(0)))
                }
                ast::Constant::Float(f) => Ok(Pattern::Float(f)),
                ast::Constant::Bool(b) => Ok(Pattern::Bool(b)),
                ast::Constant::Str(s) => Ok(Pattern::Str(s)),
                ast::Constant::None => Ok(Pattern::None),
                _ => Err(unsupported(span, "unsupported match value pattern")),
            },
            ast::Expr::UnaryOp(u) if matches!(u.op, ast::UnaryOp::USub) => {
                if let ast::Expr::Constant(c) = *u.operand
                    && let ast::Constant::Int(i) = c.value
                {
                    let val: i64 = i.to_string().parse().unwrap_or(0);
                    return Ok(Pattern::Int(-val));
                }
                Err(unsupported(span, "unsupported negative match pattern"))
            }
            _ => Err(unsupported(span, "unsupported match value pattern")),
        },
        ast::Pattern::MatchOr(mo) => {
            let mut pats = Vec::with_capacity(mo.patterns.len());
            for p in mo.patterns {
                pats.push(convert_pattern(p, span)?);
            }
            Ok(Pattern::Or(pats))
        }
        _ => Err(unsupported(span, "unsupported match pattern")),
    }
}

fn convert_type_ann(expr: ast::Expr, span: &Span) -> Result<TypeAnn, ParseError> {
    match expr {
        ast::Expr::Name(n) => Ok(TypeAnn::Named(n.id.to_string())),
        ast::Expr::Constant(c) if matches!(c.value, ast::Constant::None) => {
            Ok(TypeAnn::Named("None".to_string()))
        }
        ast::Expr::Subscript(s) => {
            let name = match *s.value {
                ast::Expr::Name(n) => n.id.to_string(),
                _ => return Err(unsupported(span, "unsupported generic annotation")),
            };
            let args = match *s.slice {
                ast::Expr::Tuple(t) => t
                    .elts
                    .into_iter()
                    .map(|e| convert_type_ann(e, span))
                    .collect::<Result<Vec<_>, _>>()?,
                other => vec![convert_type_ann(other, span)?],
            };
            Ok(TypeAnn::Generic { name, args })
        }
        ast::Expr::BinOp(b) if matches!(b.op, ast::Operator::BitOr) => {
            let mut items = Vec::new();
            let left = convert_type_ann(*b.left, span)?;
            let right = convert_type_ann(*b.right, span)?;
            if let TypeAnn::Union(l) = left {
                items.extend(l);
            } else {
                items.push(left);
            }
            if let TypeAnn::Union(r) = right {
                items.extend(r);
            } else {
                items.push(right);
            }
            Ok(TypeAnn::Union(items))
        }
        _ => Ok(TypeAnn::Named("Any".to_string())),
    }
}

fn convert_expr(expr: ast::Expr, file: &str, lines: &LineIndex) -> Result<Expr, ParseError> {
    let span = lines.span(file, expr.range().start().to_usize());
    let kind = match expr {
        ast::Expr::Constant(c) => match c.value {
            ast::Constant::Int(i) => {
                let s = i.to_string();
                match s.parse::<i64>() {
                    Ok(v) => ExprKind::Int(v),
                    Err(_) => ExprKind::BigInt(s),
                }
            }
            ast::Constant::Float(f) => ExprKind::Float(f),
            ast::Constant::Bool(b) => ExprKind::Bool(b),
            ast::Constant::Str(s) => ExprKind::Str(s),
            ast::Constant::Bytes(b) => ExprKind::Bytes(b),
            ast::Constant::None => ExprKind::None,
            _ => return Err(unsupported(&span, "unsupported constant literal")),
        },
        ast::Expr::Name(n) => ExprKind::Name(n.id.to_string()),
        ast::Expr::BinOp(b) => ExprKind::BinOp {
            left: Box::new(convert_expr(*b.left, file, lines)?),
            op: convert_binop(b.op),
            right: Box::new(convert_expr(*b.right, file, lines)?),
        },
        ast::Expr::UnaryOp(u) => ExprKind::UnaryOp {
            op: match u.op {
                ast::UnaryOp::USub => UnaryOp::Neg,
                ast::UnaryOp::UAdd => UnaryOp::Pos,
                ast::UnaryOp::Not => UnaryOp::Not,
                ast::UnaryOp::Invert => UnaryOp::Invert,
            },
            operand: Box::new(convert_expr(*u.operand, file, lines)?),
        },
        ast::Expr::BoolOp(b) => ExprKind::BoolOp {
            op: match b.op {
                ast::BoolOp::And => BoolOp::And,
                ast::BoolOp::Or => BoolOp::Or,
            },
            values: b
                .values
                .into_iter()
                .map(|v| convert_expr(v, file, lines))
                .collect::<Result<Vec<_>, _>>()?,
        },
        ast::Expr::Compare(c) => ExprKind::Compare {
            left: Box::new(convert_expr(*c.left, file, lines)?),
            ops: c.ops.into_iter().map(convert_cmpop).collect(),
            comparators: c
                .comparators
                .into_iter()
                .map(|v| convert_expr(v, file, lines))
                .collect::<Result<Vec<_>, _>>()?,
        },
        ast::Expr::Call(c) => {
            let func = Box::new(convert_expr(*c.func, file, lines)?);
            let args = c
                .args
                .into_iter()
                .map(|a| convert_expr(a, file, lines))
                .collect::<Result<Vec<_>, _>>()?;
            let kwargs = c
                .keywords
                .into_iter()
                .filter_map(|kw| {
                    let k = kw.arg?.to_string();
                    convert_expr(kw.value, file, lines).ok().map(|v| (k, v))
                })
                .collect();
            ExprKind::Call { func, args, kwargs }
        }
        ast::Expr::Attribute(a) => ExprKind::Attribute {
            value: Box::new(convert_expr(*a.value, file, lines)?),
            attr: a.attr.to_string(),
        },
        ast::Expr::Subscript(s) => ExprKind::Subscript {
            value: Box::new(convert_expr(*s.value, file, lines)?),
            index: Box::new(convert_expr(*s.slice, file, lines)?),
        },
        ast::Expr::List(l) => ExprKind::List(
            l.elts
                .into_iter()
                .map(|e| convert_expr(e, file, lines))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        ast::Expr::Tuple(t) => ExprKind::Tuple(
            t.elts
                .into_iter()
                .map(|e| convert_expr(e, file, lines))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        ast::Expr::Dict(d) => {
            let mut entries = Vec::with_capacity(d.keys.len());
            for (k, v) in d.keys.into_iter().zip(d.values) {
                let key = k.map(|ke| convert_expr(ke, file, lines)).transpose()?;
                let val = convert_expr(v, file, lines)?;
                entries.push((key, val));
            }
            ExprKind::Dict(entries)
        }
        ast::Expr::ListComp(lc) => {
            let comp = lc
                .generators
                .into_iter()
                .next()
                .ok_or_else(|| unsupported(&span, "empty comprehension"))?;
            let target = match comp.target {
                ast::Expr::Name(n) => n.id.to_string(),
                _ => return Err(unsupported(&span, "complex comprehension target")),
            };
            let iter = Box::new(convert_expr(comp.iter, file, lines)?);
            let ifs = comp
                .ifs
                .into_iter()
                .map(|e| convert_expr(e, file, lines))
                .collect::<Result<Vec<_>, _>>()?;
            ExprKind::ListComp {
                elt: Box::new(convert_expr(*lc.elt, file, lines)?),
                target,
                iter,
                ifs,
            }
        }
        ast::Expr::JoinedStr(js) => {
            let mut parts = Vec::with_capacity(js.values.len());
            for val in js.values {
                match val {
                    ast::Expr::Constant(c) => {
                        if let ast::Constant::Str(s) = c.value {
                            parts.push(FStringPart::Literal(s));
                        }
                    }
                    ast::Expr::FormattedValue(fv) => {
                        parts.push(FStringPart::Expr(Box::new(convert_expr(
                            *fv.value, file, lines,
                        )?)));
                    }
                    other => {
                        parts.push(FStringPart::Expr(Box::new(convert_expr(
                            other, file, lines,
                        )?)));
                    }
                }
            }
            ExprKind::FString(parts)
        }
        ast::Expr::IfExp(ie) => ExprKind::IfExp {
            test: Box::new(convert_expr(*ie.test, file, lines)?),
            body: Box::new(convert_expr(*ie.body, file, lines)?),
            orelse: Box::new(convert_expr(*ie.orelse, file, lines)?),
        },
        other => {
            return Err(unsupported(
                &span,
                format!("expression kind not yet supported: {:?}", other),
            ));
        }
    };
    Ok(Expr { span, kind })
}

fn convert_binop(op: ast::Operator) -> BinOp {
    match op {
        ast::Operator::Add => BinOp::Add,
        ast::Operator::Sub => BinOp::Sub,
        ast::Operator::Mult => BinOp::Mul,
        ast::Operator::Div => BinOp::Div,
        ast::Operator::FloorDiv => BinOp::FloorDiv,
        ast::Operator::Mod => BinOp::Mod,
        ast::Operator::Pow => BinOp::Pow,
        ast::Operator::BitAnd => BinOp::BitAnd,
        ast::Operator::BitOr => BinOp::BitOr,
        ast::Operator::BitXor => BinOp::BitXor,
        ast::Operator::LShift => BinOp::LShift,
        ast::Operator::RShift => BinOp::RShift,
        ast::Operator::MatMult => BinOp::Mul,
    }
}

fn convert_cmpop(op: ast::CmpOp) -> CmpOp {
    match op {
        ast::CmpOp::Eq => CmpOp::Eq,
        ast::CmpOp::NotEq => CmpOp::NotEq,
        ast::CmpOp::Lt => CmpOp::Lt,
        ast::CmpOp::LtE => CmpOp::LtE,
        ast::CmpOp::Gt => CmpOp::Gt,
        ast::CmpOp::GtE => CmpOp::GtE,
        ast::CmpOp::In => CmpOp::In,
        ast::CmpOp::NotIn => CmpOp::NotIn,
        ast::CmpOp::Is => CmpOp::Is,
        ast::CmpOp::IsNot => CmpOp::IsNot,
    }
}
