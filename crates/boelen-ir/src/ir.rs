//! Lightweight structured `BoelenIr` representation (`F1-06`).

use std::collections::BTreeMap;

use boelen_frontend::{BinOp, BoolOp, CmpOp, Pattern, UnaryOp};
use boelen_types::LoweredType;

/// Lowered IR module ready for C11 codegen (and Cranelift JIT in Phase 4).
#[derive(Debug, Clone, PartialEq)]
pub struct IrModule {
    pub file: String,
    pub globals: Vec<IrGlobalConst>,
    pub structs: Vec<IrStruct>,
    pub functions: Vec<IrFunction>,
    pub top_level: Vec<IrStmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrGlobalConst {
    pub name: String,
    pub ty: LoweredType,
    pub value: IrExpr,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrStruct {
    pub name: String,
    pub fields: BTreeMap<String, (LoweredType, bool)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrFunction {
    pub name: String,
    pub params: Vec<(String, LoweredType)>,
    pub return_type: LoweredType,
    pub locals: BTreeMap<String, (LoweredType, bool)>,
    pub loop_overflow_checks: BTreeMap<String, bool>,
    pub is_py: bool,
    pub line: usize,
    pub body: Vec<IrStmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrStmt {
    pub line: usize,
    pub kind: IrStmtKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum IrStmtKind {
    Assign {
        target: String,
        value: IrExpr,
        is_decl: bool,
    },
    SetField {
        object: String,
        field: String,
        value: IrExpr,
    },
    SetIndex {
        object: String,
        index: IrExpr,
        value: IrExpr,
    },
    AugAssign {
        target: String,
        op: BinOp,
        value: IrExpr,
    },
    Return(Option<IrExpr>),
    If {
        test: IrExpr,
        body: Vec<IrStmt>,
        orelse: Vec<IrStmt>,
    },
    ForRange {
        var: String,
        start: IrExpr,
        stop: IrExpr,
        step: IrExpr,
        overflow_check: bool,
        body: Vec<IrStmt>,
    },
    ForEach {
        var: String,
        iter: IrExpr,
        body: Vec<IrStmt>,
    },
    While {
        test: IrExpr,
        body: Vec<IrStmt>,
    },
    Match {
        subject: IrExpr,
        cases: Vec<(Pattern, Vec<IrStmt>)>,
    },
    Try {
        body: Vec<IrStmt>,
        handler: Vec<IrStmt>,
        finalbody: Vec<IrStmt>,
    },
    With {
        var: Option<String>,
        context: IrExpr,
        body: Vec<IrStmt>,
    },
    Expr(IrExpr),
    Raise(Option<IrExpr>),
    Break,
    Continue,
    Pass,
}

#[derive(Debug, Clone, PartialEq)]
pub enum IrExpr {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    None,
    Var(String),
    BinOp {
        left: Box<IrExpr>,
        op: BinOp,
        right: Box<IrExpr>,
    },
    UnaryOp {
        op: UnaryOp,
        operand: Box<IrExpr>,
    },
    BoolOp {
        op: BoolOp,
        values: Vec<IrExpr>,
    },
    Compare {
        left: Box<IrExpr>,
        op: CmpOp,
        right: Box<IrExpr>,
    },
    Call {
        func: String,
        args: Vec<IrExpr>,
    },
    MethodCall {
        object: Box<IrExpr>,
        method: String,
        args: Vec<IrExpr>,
    },
    Field {
        object: Box<IrExpr>,
        field: String,
    },
    Index {
        object: Box<IrExpr>,
        index: Box<IrExpr>,
    },
    List(Vec<IrExpr>),
    Dict(Vec<(IrExpr, IrExpr)>),
    FString(Vec<IrFPart>),
    IfExp {
        test: Box<IrExpr>,
        body: Box<IrExpr>,
        orelse: Box<IrExpr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum IrFPart {
    Literal(String),
    Expr(Box<IrExpr>),
}
