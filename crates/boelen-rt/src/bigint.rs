//! Checked `i64` arithmetic with overflow hook for auto-`BigInt` promotion (`F1-07`).

/// Checked `i64` addition. Sets `overflowed = true` when promoting to `BigInt`.
pub fn checked_add(a: i64, b: i64) -> (i64, bool) {
    match a.checked_add(b) {
        Some(v) => (v, false),
        None => (0, true),
    }
}

/// Checked `i64` subtraction.
pub fn checked_sub(a: i64, b: i64) -> (i64, bool) {
    match a.checked_sub(b) {
        Some(v) => (v, false),
        None => (0, true),
    }
}

/// Checked `i64` multiplication.
pub fn checked_mul(a: i64, b: i64) -> (i64, bool) {
    match a.checked_mul(b) {
        Some(v) => (v, false),
        None => (0, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_hooks_detect_i64_overflow() {
        assert_eq!(checked_add(1, 2), (3, false));
        assert_eq!(checked_add(i64::MAX, 1), (0, true));
        assert_eq!(checked_sub(i64::MIN, 1), (0, true));
        assert_eq!(checked_mul(i64::MAX, 2), (0, true));
    }
}
