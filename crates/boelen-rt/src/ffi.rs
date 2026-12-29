//! Exported C11 ABI symbols for `libboelen_rt.a` (`F1-07`).

use crate::bigint::{checked_add, checked_mul, checked_sub};
use crate::types::BoelenVecI64;

/// # Safety
/// `overflowed` must be null or point to a valid writable `bool`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boelen_i64_add_checked(a: i64, b: i64, overflowed: *mut bool) -> i64 {
    let (res, ov) = checked_add(a, b);
    if !overflowed.is_null() {
        unsafe { *overflowed = ov };
    }
    res
}

/// # Safety
/// `overflowed` must be null or point to a valid writable `bool`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boelen_i64_sub_checked(a: i64, b: i64, overflowed: *mut bool) -> i64 {
    let (res, ov) = checked_sub(a, b);
    if !overflowed.is_null() {
        unsafe { *overflowed = ov };
    }
    res
}

/// # Safety
/// `overflowed` must be null or point to a valid writable `bool`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boelen_i64_mul_checked(a: i64, b: i64, overflowed: *mut bool) -> i64 {
    let (res, ov) = checked_mul(a, b);
    if !overflowed.is_null() {
        unsafe { *overflowed = ov };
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

fn validate_vec_header(v: &BoelenVecI64) -> bool {
    if v.cap < v.len {
        return false;
    }
    if (v.len > 0 || v.cap > 0) && v.data.is_null() {
        return false;
    }
    v.cap.checked_mul(std::mem::size_of::<i64>()).is_some()
}

/// # Safety
/// `v` must be null or point to a valid [`BoelenVecI64`] created by `boelen_vec_i64_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boelen_vec_i64_push(v: *mut BoelenVecI64, val: i64) {
    if v.is_null() {
        return;
    }
    let header = unsafe { &mut *v };
    if !validate_vec_header(header) {
        return;
    }
    unsafe {
        let mut vec = if header.data.is_null() {
            Vec::new()
        } else {
            Vec::from_raw_parts(header.data, header.len, header.cap)
        };
        vec.push(val);
        let ptr = vec.as_mut_ptr();
        let len = vec.len();
        let cap = vec.capacity();
        std::mem::forget(vec);
        header.data = ptr;
        header.len = len;
        header.cap = cap;
    }
}

/// # Safety
/// `v` must be null or point to a valid [`BoelenVecI64`] created by `boelen_vec_i64_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boelen_vec_i64_free(v: *mut BoelenVecI64) {
    if v.is_null() {
        return;
    }
    let header = unsafe { &mut *v };
    if !validate_vec_header(header) {
        return;
    }
    unsafe {
        if !header.data.is_null() {
            drop(Vec::from_raw_parts(header.data, header.len, header.cap));
            header.data = std::ptr::null_mut();
            header.len = 0;
            header.cap = 0;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn boelen_print_bool(b: bool) {
    print!("{}", if b { "True" } else { "False" });
}

#[unsafe(no_mangle)]
pub extern "C" fn boelen_print_float(x: f64) {
    let s = format!("{x:.15}");
    let trimmed = if s.contains('.') && !s.contains('e') && !s.contains('E') {
        let t = s.trim_end_matches('0');
        if t.ends_with('.') {
            format!("{t}0")
        } else {
            t.to_string()
        }
    } else {
        s
    };
    print!("{trimmed}");
}
