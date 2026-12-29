//! Boelen frontend: Pythonic Tier 1-3 parser, AST, and rule checks (Phase 1).

pub mod ast;
pub mod diagnostics;
pub mod parser;
pub mod rules;

pub use ast::{
    BinOp, BoelenAst, BoolOp, ClassDef, CmpOp, Comprehension, Decorator, ExceptHandler, Expr,
    ExprKind, FStringPart, FunctionDef, MatchCase, Param, Pattern, Span, Stmt, StmtKind, TypeAnn,
    UnaryOp, WithItem,
};
pub use diagnostics::{Diagnostic, Severity};
pub use parser::{ParseError, parse_module};
pub use rules::{check_rules, is_upper_snake_case};
