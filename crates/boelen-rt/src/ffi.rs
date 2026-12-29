//! Exported C11 ABI symbols for `libboelen_rt.a` (`F1-07`).

use crate::bigint::{checked_add, checked_mul, checked_sub};
use crate::types::BoelenVecI64;

/// # Safety
/// `overflowed` must be null or point to a valid writable `bool`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boelen_i64_add_checked(a: i64, b: i64, overflowed: *mut bool) -> i64 {
    let (res, ov) = checked_add(a, b);
    if ov && !overflowed.is_null() {
        unsafe { *overflowed = true };
    }
    res
}

/// # Safety
/// `overflowed` must be null or point to a valid writable `bool`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boelen_i64_sub_checked(a: i64, b: i64, overflowed: *mut bool) -> i64 {
    let (res, ov) = checked_sub(a, b);
    if ov && !overflowed.is_null() {
        unsafe { *overflowed = true };
    }
    res
}

/// # Safety
/// `overflowed` must be null or point to a valid writable `bool`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boelen_i64_mul_checked(a: i64, b: i64, overflowed: *mut bool) -> i64 {
    let (res, ov) = checked_mul(a, b);
    if ov && !overflowed.is_null() {
        unsafe { *overflowed = true };
    }
    res
}

#[unsafe(no_mangle)]
pub extern "C" fn boelen_vec_i64_new() -> BoelenVecI64 {
    BoelenVecI64 {
        data: std::ptr::null_mut(),
        len: 0,
        cap: 0,
    }
}

/// # Safety
/// `v` must be null or point to a valid [`BoelenVecI64`] created by `boelen_vec_i64_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boelen_vec_i64_push(v: *mut BoelenVecI64, val: i64) {
    if v.is_null() {
        return;
    }
    unsafe {
        let mut vec = if (*v).data.is_null() {
            Vec::new()
        } else {
            Vec::from_raw_parts((*v).data, (*v).len, (*v).cap)
        };
        vec.push(val);
        let ptr = vec.as_mut_ptr();
        let len = vec.len();
        let cap = vec.capacity();
        std::mem::forget(vec);
        (*v).data = ptr;
        (*v).len = len;
        (*v).cap = cap;
    }
}

/// # Safety
/// `v` must be null or point to a valid [`BoelenVecI64`] created by `boelen_vec_i64_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boelen_vec_i64_free(v: *mut BoelenVecI64) {
    if v.is_null() {
        return;
    }
    unsafe {
        if !(*v).data.is_null() {
            drop(Vec::from_raw_parts((*v).data, (*v).len, (*v).cap));
            (*v).data = std::ptr::null_mut();
            (*v).len = 0;
            (*v).cap = 0;
        }
    }
}
