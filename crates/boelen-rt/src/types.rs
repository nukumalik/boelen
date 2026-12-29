//! Core C-ABI compatible runtime types (`F1-07`).

use std::collections::HashMap;
use std::sync::Arc;

/// Safe Rust refcounted UTF-8 string wrapper (NOT `#[repr(C)]`; use [`BoelenStrC`] at C FFI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoelenStr(pub Arc<str>);

/// Safe Rust refcounted immutable byte slice (NOT `#[repr(C)]`; use [`BoelenBytesC`] at C FFI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoelenBytes(pub Arc<[u8]>);

/// C-ABI `BoelenStr` matching `runtime/boelen_rt.h`.
///
/// Ownership contract:
/// - `refcount == 0`: borrowed view; caller must NOT free or mutate `ptr`.
/// - `refcount > 0`: cooperatively owned refcounted buffer.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct BoelenStrC {
    pub ptr: *const std::ffi::c_char,
    pub len: usize,
    pub refcount: u32,
}

/// C-ABI `BoelenBytes` matching `runtime/boelen_rt.h`.
///
/// Ownership contract:
/// - `refcount == 0`: borrowed view; caller must NOT free or mutate `ptr`.
/// - `refcount > 0`: cooperatively owned refcounted buffer.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct BoelenBytesC {
    pub ptr: *mut u8,
    pub len: usize,
    pub refcount: u32,
}

/// C-ABI `Vec<i64>` descriptor.
#[repr(C)]
#[derive(Debug)]
pub struct BoelenVecI64 {
    pub data: *mut i64,
    pub len: usize,
    pub cap: usize,
}

/// C-ABI `Vec<f64>` descriptor matching `runtime/boelen_rt.h`.
#[repr(C)]
#[derive(Debug)]
pub struct BoelenVecF64 {
    pub data: *mut f64,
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

// Compile-time ABI layout assertions matching `runtime/boelen_rt.h`.
const _: () = {
    use core::mem::{offset_of, size_of};
    assert!(offset_of!(BoelenStrC, ptr) == 0);
    assert!(offset_of!(BoelenStrC, len) == size_of::<usize>());
    assert!(offset_of!(BoelenStrC, refcount) == 2 * size_of::<usize>());
    assert!(offset_of!(BoelenBytesC, ptr) == 0);
    assert!(offset_of!(BoelenBytesC, len) == size_of::<usize>());
    assert!(offset_of!(BoelenBytesC, refcount) == 2 * size_of::<usize>());
    assert!(offset_of!(BoelenVecI64, data) == 0);
    assert!(offset_of!(BoelenVecI64, len) == size_of::<usize>());
    assert!(offset_of!(BoelenVecI64, cap) == 2 * size_of::<usize>());
    assert!(offset_of!(BoelenVecF64, data) == 0);
    assert!(offset_of!(BoelenVecF64, len) == size_of::<usize>());
    assert!(offset_of!(BoelenVecF64, cap) == 2 * size_of::<usize>());
};

/// Dynamic string-keyed fallback map (`dict[str, T]`).
#[derive(Debug, Clone, Default)]
pub struct BoelenMap<V>(pub HashMap<String, V>);
