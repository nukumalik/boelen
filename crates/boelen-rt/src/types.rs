//! Core C-ABI compatible runtime types (`F1-07`).

use std::collections::HashMap;
use std::sync::Arc;

/// Refcounted UTF-8 string view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoelenStr(pub Arc<str>);

/// Refcounted immutable byte slice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoelenBytes(pub Arc<[u8]>);

/// C-ABI `Vec<i64>` descriptor.
#[repr(C)]
#[derive(Debug)]
pub struct BoelenVecI64 {
    pub data: *mut i64,
    pub len: usize,
    pub cap: usize,
}

/// C-ABI `Option<i64>`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoelenOptI64 {
    pub is_some: bool,
    pub value: i64,
}

/// C-ABI `Option<f64>`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoelenOptF64 {
    pub is_some: bool,
    pub value: f64,
}

/// C-ABI `Result<i64, i64>`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoelenResultI64 {
    pub is_ok: bool,
    pub ok: i64,
    pub err_code: i64,
}

/// Dynamic string-keyed fallback map (`dict[str, T]`).
#[derive(Debug, Clone, Default)]
pub struct BoelenMap<V>(pub HashMap<String, V>);
