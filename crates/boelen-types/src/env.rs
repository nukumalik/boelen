//! Boelen type representation and environment (`F1-03`).

use std::collections::BTreeMap;

use boelen_frontend::TypeAnn;

/// High-level inferred Boelen type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoelenType {
    Int,
    Float,
    Bool,
    Str,
    Bytes,
    None,
    Any,
    List(Box<BoelenType>),
    Dict {
        key: Box<BoelenType>,
        value: Box<BoelenType>,
    },
    AutoStruct {
        name: String,
        fields: BTreeMap<String, StructField>,
    },
    Optional(Box<BoelenType>),
    Dataclass(String),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructField {
    pub ty: BoelenType,
    pub optional: bool,
}

impl BoelenType {
    /// Convert a source [`TypeAnn`] into a [`BoelenType`].
    pub fn from_ann(ann: &TypeAnn) -> Self {
        match ann {
            TypeAnn::Named(n) => match n.as_str() {
                "int" => Self::Int,
                "float" => Self::Float,
                "bool" => Self::Bool,
                "str" => Self::Str,
                "bytes" => Self::Bytes,
                "None" => Self::None,
                "Any" => Self::Any,
                other => Self::Dataclass(other.to_string()),
            },
            TypeAnn::Generic { name, args } => match name.as_str() {
                "list" | "List" => Self::List(Box::new(
                    args.first().map(Self::from_ann).unwrap_or(Self::Any),
                )),
                "dict" | "Dict" => Self::Dict {
                    key: Box::new(args.first().map(Self::from_ann).unwrap_or(Self::Str)),
                    value: Box::new(args.get(1).map(Self::from_ann).unwrap_or(Self::Any)),
                },
                "Optional" => Self::Optional(Box::new(
                    args.first().map(Self::from_ann).unwrap_or(Self::Any),
                )),
                _ => Self::Any,
            },
            TypeAnn::Union(items) => {
                let non_none: Vec<_> = items
                    .iter()
                    .map(Self::from_ann)
                    .filter(|t| *t != Self::None)
                    .collect();
                let has_none = items
                    .iter()
                    .any(|t| matches!(t, TypeAnn::Named(n) if n == "None"));
                if has_none && non_none.len() == 1 {
                    Self::Optional(Box::new(non_none[0].clone()))
                } else {
                    Self::Any
                }
            }
        }
    }

    /// Merge two types during inference (e.g. `int` + `float` -> `float`).
    pub fn unify(&self, other: &Self) -> Self {
        if self == other {
            return self.clone();
        }
        match (self, other) {
            (Self::Unknown, t) | (t, Self::Unknown) => t.clone(),
            (Self::Int, Self::Float) | (Self::Float, Self::Int) => Self::Float,
            (Self::None, t) | (t, Self::None) => {
                if let Self::Optional(_) = t {
                    t.clone()
                } else {
                    Self::Optional(Box::new(t.clone()))
                }
            }
            (Self::Optional(inner), t) | (t, Self::Optional(inner)) => {
                Self::Optional(Box::new(inner.unify(t)))
            }
            _ => Self::Any,
        }
    }
}

/// Information recorded for a local variable or parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalInfo {
    pub ty: BoelenType,
    pub is_mut: bool,
    pub is_const: bool,
}

/// Scoped type environment used during inference.
#[derive(Debug, Clone, Default)]
pub struct TypeEnv {
    pub globals: BTreeMap<String, BoelenType>,
    pub dataclasses: BTreeMap<String, BTreeMap<String, BoelenType>>,
    pub functions: BTreeMap<String, (Vec<BoelenType>, BoelenType)>,
}
