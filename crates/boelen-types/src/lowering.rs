//! Smart Type Lowering: `BoelenType` -> native Rust/C ABI representation (`F1-03`).

use crate::env::BoelenType;

/// Lowered ABI-level type emitted by `boelen-ir` / `boelen-codegen-c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoweredType {
    I64,
    F64,
    Bool,
    Str,
    Bytes,
    Vec(Box<LoweredType>),
    HashMap(Box<LoweredType>),
    AutoStruct(String),
    Option(Box<LoweredType>),
    Dataclass(String),
    Unit,
    AnyVal,
}

/// Lower a [`BoelenType`] to its fastest native representation.
pub fn lower_type(ty: &BoelenType) -> LoweredType {
    match ty {
        BoelenType::Int => LoweredType::I64,
        BoelenType::Float => LoweredType::F64,
        BoelenType::Bool => LoweredType::Bool,
        BoelenType::Str => LoweredType::Str,
        BoelenType::Bytes => LoweredType::Bytes,
        BoelenType::None => LoweredType::Unit,
        BoelenType::List(inner) => LoweredType::Vec(Box::new(lower_type(inner))),
        BoelenType::Dict { value, .. } => LoweredType::HashMap(Box::new(lower_type(value))),
        BoelenType::AutoStruct { name, .. } => LoweredType::AutoStruct(name.clone()),
        BoelenType::Optional(inner) => LoweredType::Option(Box::new(lower_type(inner))),
        BoelenType::Dataclass(name) => LoweredType::Dataclass(name.clone()),
        BoelenType::Any | BoelenType::Unknown => LoweredType::AnyVal,
    }
}
